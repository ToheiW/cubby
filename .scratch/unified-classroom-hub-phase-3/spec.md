# Unified Classroom Hub — Phase 3: Photo Coverage + On-Device CoreML Face Tagging

Status: ready-for-agent

## Problem Statement

Phase 1 ([spec](../unified-classroom-hub-phase-1/spec.md)) established the Classroom Hub SQLite schema, `classroom_photos` SHA-256 blob sync, Photo Coverage domain invariants, pure-Rust face-gallery matcher, and device-local `FaceCache`. Phase 2 ([spec](../unified-classroom-hub-phase-2/spec.md)) delivered the FieldNotes observation and monthly narrative workflows across **Cubby**'s macOS desktop `Classroom` shell, iPhone 5-tab companion (`Plan` / `Class`), and MCP server.

However, teachers still cannot manage **Photo Activities**, import classroom photographs from iPhone or Mac, track who is missing from an activity, assemble a single parent album ensuring every photographed child is represented, run on-device CoreML face tagging (`Name ✓` suggestion chips and borderline review queues), manage opt-in student face enrolment, or prepare and export **Semester** photo reports inside **Cubby**. Phase 3 completes the Photo Coverage workflow across macOS desktop, iPhone (including Free Apple Developer Account import paths), on-device CoreML, and safe read-only MCP boundaries.

## Solution

Deliver Photo Coverage and on-device CoreML face tagging seamlessly inside the Phase 2 **Classroom** workspace on macOS and iPhone, optimized around the teacher's two core loops:

1. **Daily Post-Activity Loop (Mac & iPhone):** Rapidly create or open a **Photo Activity**, import photos (Mac drag-and-drop / file picker; iPhone Free-Personal-Team-friendly `PhotosPicker`, zero-App-Group `CFBundleDocumentTypes` + `.onOpenURL` routing sheet, `AppIntents` shortcut support for Photos.app multi-select, plus optional App Group Share Extension routing), run quiet off-main-thread CoreML face detection & matching (`YuNet.mlpackage` + `SFace.mlpackage`), accept one-tap `Name ✓` suggestion chips or resolve borderline faces without auto-bumping manual coverage, spot missing (`0`) **Students** immediately in the **Activity Roster**, and use an ephemeral **"Pick for Parents"** single-album batch selection that marks every tagged child covered on the roster (including group shots) before exporting/sharing the entire album in one action.
2. **Opt-In Student Face Enrolment & Quiet Semester Management (Mac):** Integrate per-**Student** `face_consent`, the 20-slot **Reference Gallery**, quality-gated enrolment portrait uploads, and **Forget face data** (permanent unlink, never OS Trash) directly into Phase 2's **Student Inspector** drawer on Mac (with scannable enrolment pills on the roster and read-only status on iPhone), while keeping **Semester** creation/editing quietly tucked inside Mac's `Manage Class ⋯ → Semesters` and auto-selecting the current **Semester** silently by date.
3. **Semester Photo Reports & Safe Read-Only MCP:** Add the `Semester Photo` sub-tab inside `Classroom → Reports` on Mac matching standalone Photo Coverage's exact rules (2 distinct categories from *English* / *IB* / *Art* × 2–3 photos = **Ready**, 4th-photo confirmation, manual **Done ✓** auto-cleared on change, dismissible notices, `Used` activities summary, and exact `<Student>/<Student> <Activity> 1.<ext>` folder export), show lightweight category counts and an optional `★ Report` star on iPhone, and expose strictly non-biometric read-only coverage/gap summaries to MCP.

> **Rust / FFI / CoreML / Native Scope Callout:** Phase 3 touches `crates/cubby-core` (Photo Coverage & `FaceCache` desktop session protocol ops, `FaceInferencePort` trait + resumable job orchestrator, report/batch export helpers, and non-biometric read-only MCP coverage tools), `src-tauri/` (Specta TypeScript binding regeneration, safe path-validated `classroom_photos/` media/thumbnail serving, macOS `cubby-face-worker` + `.mlpackage` bundling, Finder reveal & clipboard file-copy actions), `crates/cubby-ffi` + `CubbyCore.xcframework` rebuild (`scripts/verify-ios.sh --rebuild-xcframework`), `ios/` (shared `CubbyFaceCoreML` Swift module targeting macOS + iOS, `Class → Photos` SwiftUI views & background CoreML worker, `CFBundleDocumentTypes` + `.onOpenURL`, `AppIntents`, and optional `CubbyShareStaging`/`CubbyShareExtensionCore` destination routing), and a one-time CoreML model conversion script.

---

## User Stories

### Quiet Workspace Navigation & Semester Management

1. As a teacher on Mac, I want `Photo Activities` to sit as the second top tab inside Phase 2's single `Classroom` sidebar workspace (`Daily Log | Photo Activities | Students | Reports`) with no **Class** name cluttering everyday headers, so that observations and photos feel like one unified app.
2. As a teacher on iPhone, I want `Photos` to sit as the middle segment inside Tab 2 (`Class`: `Notes | Photos | Roster`) with no **Class** name cluttering the header, preserving the 5-tab bar (`Plan`, `Class`, `Gemini`, `Library`, `Calendar`).
3. As a teacher who only updates **Semesters** every six months, I want **Cubby** to auto-select the active unarchived **Semester** silently by today's date (falling back to the most recent unarchived **Semester**) without displaying noisy Semester chrome when only one active **Semester** exists.
4. As a teacher opening `Photo Activities` or `Reports → Semester Photo` in a **Vault** with zero **Semesters** yet, I want a clean first-run setup card with a smart default name based on the current date (such as *2026–27 Fall*) and optional start/end dates, so that I can get started in one click.
5. As a teacher managing **Semesters** twice a year on Mac, I want **Semester** creation, renaming, date editing, and empty-**Semester** deletion tucked quietly inside `Classroom → Students → Manage Class ⋯ → Semesters` (and reachable at the bottom of the subtle Semester switcher whenever >1 **Semester** exists), with deletion refused whenever a **Semester** still holds **Photo Activities**.

### Photo Activities, Fast Import & Unassigned Photos

6. As a teacher finishing a classroom activity, I want to create a **Photo Activity** (`Name`, `Date` defaulting to today, optional `Category` from *English*, *IB*, or *Art*) quickly on both Mac and iPhone, automatically snapshotting my active **Students** into its **Activity Roster** with manual `photo_count = 0`.
7. As a teacher on Mac, I want to import **Classroom Photos** directly into a **Photo Activity** (or **Unassigned**) via drag-and-drop or the native file picker, copying them safely into `classroom_photos/photos/` with SHA-256 verification for peer sync.
8. As a teacher on iPhone using a Free Apple Developer Account (Personal Team without App Groups), I want to multi-select 1–50+ photos right inside `Class → Photos` or inside an Activity using native `PhotosPicker` (preserving EXIF orientation and HEIC/JPEG data) with zero special entitlements required.
9. As a teacher sharing photos or files to **Cubby** from WeChat, Files, or Mail on a Free Personal Team iPhone, I want **"Cubby"** to appear in iOS's *"Open in / Copy to"* share row via `CFBundleDocumentTypes` + `.onOpenURL`, auto-routing non-images directly to **Cubby Inbox** and showing an in-app routing sheet for images (`Classroom Photos` with recent **Photo Activity** chips + `Unassigned` vs `Cubby Inbox`).
10. As a teacher sharing multiple photos straight from Apple Photos on a Free Personal Team iPhone, I want an in-app `AppIntents` action (*Import Classroom Photos*) that works with a 1-step Apple Shortcut in the iOS Share Sheet without needing App Groups or a paid developer account.
11. As a teacher running on a paid Apple Developer Account or iOS Simulator with App Groups provisioned, I want `CubbyShareExtension` to remain pure Swift (zero `CubbyCore.xcframework` linkage), keeping zero-tap auto-dismiss to **Cubby Inbox** for non-images while showing a lightweight destination picker (`Classroom Photos` with cached recent **Photo Activities** + `Unassigned`, sticky last-used Activity, vs `Cubby Inbox`) for image-only batches, degrading gracefully when App Groups are absent.
12. As a teacher on both Mac and iPhone, I want an `Unassigned (N)` bucket surfaced at the top of `Photo Activities` / `Class → Photos` **only when `N > 0`**, letting me multi-select photos to move into an existing or newly created **Photo Activity** or delete them (to reversible OS Trash on Mac).
13. As a teacher on iPhone, I want to edit a **Photo Activity**'s `Name`, `Date`, `Category`, and **Set as Cover** (either from any photo inside the Activity or via `PhotosPicker`), while keeping non-destructive **Delete Activity** (moving photos to **Unassigned** with notice) and **Activity Roster** snapshot editing on MacBook to prevent accidental classroom edits.

### Tagging, Coverage Tracking & Single-Album Parent Selection

14. As a teacher on Mac opening a **Photo Activity**, I want a calm two-pane split — **Left Activity Roster Rail** and **Right Photo Grid + collapsible Review Tray** — where children with `photo_count = 0` stand out immediately (with a `Missing only` filter), manual `− count +` steppers stay under my control, and an explicit **`Sync count ↑`** button raises counts up to each child's tagged photo count without ever lowering a count.
15. As a teacher tagging photos on both Mac and iPhone, I want clear face-matching suggestions displayed as one-tap **`Name ✓`** chips directly on photo cards (with a subtle `×` to reject a wrong suggestion via IoU-keyed `face_rejections`), and I want accepting any face chip or review pick to record provenance (`face chip` / `review queue`) while **never** auto-bumping manual `photo_count`.
16. As a teacher resolving borderline faces (between `FLOOR = 0.60` and clear-match margin), I want a compact collapsible **Review Suggestions** bar on Mac and a collapsible inline 1-card Review bar right above the photo grid on iPhone showing the face crop, top-3 candidate chips, **`Not listed`** (manual roster pick + rejection of top-3), and **`Dismiss`** (box-keyed `face_dismissals` synced via IoU ≥ 0.5 so background/adult faces never return on either device).
17. As a teacher inspecting a full photo on Mac or iPhone, I want a clean Lightbox / Photo Detail view showing detected face boxes, manual **Student** tag toggles, **Set as Cover**, **Move to Activity / Unassigned** (respecting Phase 1's tag-preservation and face-tag demotion rules), **★ Semester Report** toggle (when the Activity has a category), and delete (to reversible macOS Trash).
18. As a teacher assembling one shared album of the best photos to upload to all parents after an activity, I want an ephemeral **"Pick for Parents"** single-album multi-select mode inside any **Photo Activity** (on both Mac and iPhone) where selecting any photo — including group shots tagged with multiple children — immediately marks every tagged child as **covered in this album** on the **Activity Roster** (`N/M kids covered`), highlighting still-uncovered photographed children so clicking a missing child's name jumps straight to their photos.
19. As a teacher finishing my single-album parent picks, I want one action to share/export the entire selected batch at once — opening the native **iOS Share Sheet** (`UIActivityViewController`) on iPhone, or **Export Selected to Folder** (original filenames with `-2`/`-3` collision suffixes, revealing in Finder) and **Copy Files to Clipboard** (for pasting straight into WeChat Desktop or a browser upload dialog) on Mac — without polluting `vault.db` with temporary selection state.

### Opt-In Student Face Enrolment & Biometric Privacy

20. As a teacher on Mac, I want `Classroom → Students` to display subtle scannable face-matching status pills (`Enrolled · N` / `Consent off`) on each student row and house full face-matching controls inside Phase 2's slide-over **Student Inspector** drawer, with per-**Student** `face_consent` strictly off by default and no global master switch.
21. As a teacher enrolling a consented **Student** on Mac, I want to view their **Reference Gallery** (up to 20 slots distinguishing `Enrolment` portraits from `From photo` accepted face tags), add enrolment portraits via file picker (with clear quality-gate feedback for `width ≥ 80px`, `score ≥ 0.80`, `sharpness ≥ 40.0` and an inline face picker if a portrait contains multiple faces), and remove individual references cleanly.
22. As a teacher revoking consent or running **Forget face data** for a **Student** on Mac, I want an explicit confirmation warning that managed enrolment files under `classroom_photos/enrolments/` will be **permanently unlinked** (never sent to macOS Trash), their **Reference Gallery** cleared, their face-bound **Photo Tags** demoted to *was a face tag*, and their cached embeddings purged locally on Mac and on iPhone upon next sync — while keeping manual coverage and semester reports completely untouched.
23. As a teacher on iPhone, I want `Class → Roster → Student Detail` to show read-only face enrolment status (keeping consent toggles, enrolment portrait uploads, and **Forget face data** on MacBook), while accepting `Name ✓` chips or Review Queue items on iPhone still automatically appends high-quality, non-duplicate (`< 0.97`) `photo_id` references up to the 20-slot gallery cap for opted-in **Students**.

### On-Device CoreML Inference & Responsive Background Analysis

24. As a teacher using both MacBook and iPhone completely offline, I want both devices to bundle and run the exact same CoreML models (`YuNet.mlpackage` + `SFace.mlpackage`) on the Apple Neural Engine via a shared Swift implementation (`CubbyFaceCoreML`), producing consistent face boxes and embeddings without ever downloading models at runtime or placing raw embedding vectors in `vault.db`.
25. As a teacher browsing and tagging photos in class, I want CoreML analysis to run strictly off the main thread with throttled UI updates, never run on an Activity when zero roster students have `face_consent` + references, never run an eager full-Vault scan on launch, start automatically only on newly imported photos or when opening an Activity with unanalysed photos, checkpoint progress in `FaceCache.local_face_jobs` with **Pause / Resume**, skip unreadable files with an explicit `unreadable_reason`, and auto-pause on iPhone under Low Power Mode or `.serious` thermal pressure.
26. As a teacher syncing between MacBook and iPhone over LAN, I want both devices to reconcile their local `FaceCache` immediately after sync completes — purging cached vectors for any child whose consent was revoked or whose **Forget face data** synced from the peer, cleaning up deleted photo cache rows, and refreshing open Photo Activities, Students, and Semester Photo Reports automatically.

### Semester Photo Reports & Export

27. As a teacher on Mac opening `Classroom → Reports → Semester Photo`, I want a class-wide overview showing every active **Student**'s progress across *English*, *IB*, and *Art* (available photos + selected picks + status), status filter pills (`All`, `Not Ready`, `Ready`, `Not Done`, `Ready, not Done`, `With one photo`, `Done`), a collapsible **Used activities** summary (`Used · N activities`), and dismissible `photo_report_notices`, so that I can quickly spot both standout multi-photo activities and children who still need photos in a category.
28. As a teacher selecting a **Student**'s semester report photos on Mac, I want a focused picker with a Class Stepper (`← Student (i of N) →`, matching Phase 2's Monthly Narrative Report Studio) enforcing Photo Coverage's exact rules: two **Photo Activities** from two different categories (*English*, *IB*, *Art*), 2–3 photos per activity for **Ready** (allowing a 4th photo behind explicit confirmation), automatic clearing of **Done ✓** on any selection change, and refusal of category edits that would break any student's report.
29. As a teacher exporting **Semester** photo reports on Mac, I want an **Export Reports** modal letting me pick the scope (**Done**, **Ready**, or **All with selections**, defaulting smartly to `Done` → `Ready` → `All`) and destination folder, creating one folder per student (`<ChosenFolder>/<Safe Student Name>/`) with files named `<Safe Student Name> <Safe Activity Name> 1.<ext>` (merging existing folders, overwriting matching filenames, skipping and listing missing sources), displaying per-student summaries and warnings (warnings first), and offering **Reveal in Finder**.
30. As a teacher on iPhone, I want `Class → Roster → Student Detail` to show a compact read-only **Semester** category coverage summary (e.g., *English 2 · IB 0 · Art 3*) and an optional **★ Report** toggle on categorized Activity photo details, keeping full report sign-off and folder export on MacBook.

### Safe Non-Biometric MCP Surface

31. As a teacher asking desktop MCP (Claude/Cursor) or iPhone's embedded **Gemini** *"Who still needs IB or Art photos this semester?"* or *"Which students were missed in Leaf Rubbings?"*, I want strictly non-biometric, read-only coverage and report-gap summaries exposed via MCP — while keeping all photo file paths, filenames, images, `face_consent`, face boxes, **Reference Gallery** pointers, `FaceCache` data, and Photo Coverage writes/deletes completely excluded from MCP.

---

## Implementation Decisions

> All implementation builds strictly on the behavioral contracts of [Phase 1](../unified-classroom-hub-phase-1/spec.md) and [Phase 2](../unified-classroom-hub-phase-2/spec.md) without hardcoding unmerged Phase 1/2 symbol names. Follow [docs/standards/rust.md](../../docs/standards/rust.md), [docs/standards/svelte.md](../../docs/standards/svelte.md), and [docs/standards/ios.md](../../docs/standards/ios.md).

### 1. CoreML Conversion & Shared `CubbyFaceCoreML` Engine (`ADR-0019`)

- **Model Conversion & Offline Bundling:**
  - Add a reproducible conversion script converting OpenCV Zoo `face_detection_yunet_2023mar.onnx` and `face_recognition_sface_2021dec.onnx` into CoreML `YuNet.mlpackage` and `SFace.mlpackage` (FP16 weights targeting `MLComputeUnits.all` / Apple Neural Engine, ~19 MB combined) and verifying ≥ 0.999 cosine similarity parity against ONNX FP32 reference embeddings across test faces.
  - Assign an explicit versioned `model_id` constant (e.g., `"yunet2023mar-sface2021dec-coreml-v1"`) recorded in `FaceCache` so any future model upgrade automatically triggers clean local cache invalidation without touching `vault.db`.
  - Bundle compiled/packaged models directly inside both the macOS Tauri app bundle and the iOS `CubbyApp` bundle (100% offline, never downloaded at runtime, never bundled in `CubbyShareExtension`).
- **Shared Apple Swift Module (`CubbyFaceCoreML`):**
  - Add a Swift target inside the existing multi-platform Apple package (targeting `.iOS(.v17)` and `.macOS(.v14)`) encapsulating:
    - EXIF-orientation-normalized image decoding (`ImageIO` / `CGImage`) for HEIC, JPEG, PNG, and WebP, with safe downscale caps to keep peak memory flat on 48 MP iPhone captures.
    - YuNet CoreML face detection returning normalized bounding boxes, confidence scores, 5 facial landmarks, and frontal-pose checks.
    - 5-point similarity-transform alignment warp matching Phase 1's pure-Rust `TEMPLATE`, Laplacian-variance sharpness scoring (`MIN_REF_SHARPNESS = 40.0`), and SFace CoreML L2-normalized 128-d embeddings.
    - Structured unreadable-image error classification so corrupt/unsupported files never stall a job cursor.
  - **iPhone host:** Imported directly in-process by `CubbyAppCore` behind `FaceInferencePort` (never linked into `CubbyShareExtension`).
  - **macOS host:** Compiled as a tiny persistent macOS helper executable (`cubby-face-worker`) sharing the exact same `CubbyFaceCoreML` library, bundled into `src-tauri`, speaking newline-delimited JSON over stdio to `cubby-core`'s Rust `FaceInferencePort` trait. Keeps Cargo builds free of Swift runtime linker flags, isolates image-decode memory from the desktop host, and guarantees bit-identical embeddings between Mac and iPhone.

### 2. Core Rust Photo Coverage Orchestrator, Export Helpers & Desktop Protocol (`crates/cubby-core`, `src-tauri/`)

- **Face Inference Orchestration & `FaceCache` Lifecycle (`cubby-core`):**
  - Define a thin Rust `FaceInferencePort` trait (`detect_and_embed_photo`, `detect_and_embed_enrolment`, `model_id`) with a deterministic fake adapter for `cargo test` and the `cubby-face-worker` stdio adapter on macOS.
  - Build a resumable background activity analyser backed by Phase 1's `FaceCache` (`local_face_jobs`, `cached_photo_state`, `cached_photo_faces`, `cached_enrolment_embeddings`) and pure-Rust matcher (`FLOOR = 0.60`, `MARGIN = 0.30`, `GALLERY_CAP = 20`, `DUPLICATE_SIMILARITY = 0.97`, `IOU_MATCH = 0.5`):
    - Strictly gated on ≥ 1 student on the Activity Roster having `face_consent == true` and ≥ 1 **Reference Gallery** entry.
    - Computes missing local embeddings for synced `face_references` pointers on demand before matching an Activity's photos.
    - Supports `start` / `pause` / `resume`, checkpoints `cursor_photo_id` per photo, records `unreadable_reason` on decode failures, and emits throttled progress snapshots for UI responsiveness.
    - Provides a fast post-sync `reconcile_face_cache` pass invoked after every LAN sync or `vault_db_watcher` update: purges all cached embeddings for any student with `face_consent == 0` or deleted `face_references`, deletes orphaned photo cache rows, and marks affected activities stale when newly synced references arrive.
- **Export Helpers (`cubby-core`):**
  - Port standalone Photo Coverage's proven export behavior verbatim:
    - **Semester Photo Report export (`copy_reports`):** Writes one folder per student directly inside the chosen destination (`<ChosenFolder>/<Safe Student Name>/`), naming files `<Safe Student Name> <Safe Activity Name> 1.<ext>` in photo order, merging existing folders, overwriting matching filenames, sanitizing forbidden path characters and dot-only names via `safe_name`, skipping and reporting missing sources, and returning per-student counts and warnings sorted warnings-first. Supports `scope: "done" | "ready" | "all"`.
    - **Single-Album Parent Batch export (`copy_into`):** Copies selected activity photos into a chosen folder keeping original filenames with `-2`, `-3` collision suffixes and listing any missing sources.
- **Desktop Session Protocol & Tauri Media Plumbing (`crates/cubby-core`, `src-tauri/`):**
  - Extend the Specta-exported desktop session protocol with typed ops delegating to Phase 1's `Vault` modules + `FaceCache`:
    - **Semesters:** list, active-semester resolution (by date → latest unarchived), create, update, delete (with non-empty guard).
    - **Photo Activities & Rosters:** list (filtered by Semester & optional category), create (auto-snapshotting active students), update (with category-change report guard), update roster snapshot, set/clear managed cover photo, manual `photo_count` set/increment, upward-only `Sync count ↑`, non-destructive delete to **Unassigned**.
    - **Classroom Photos & Tags:** batch import (copy + SHA-256 verify into `classroom_photos/photos/`), list by Activity or **Unassigned**, move batch between Activities / **Unassigned**, delete (via `TrashAdapter`), manual tag add/remove, accept clear face chip / review candidate / backfill (with automatic quality-gated, deduped, 20-capped Reference Gallery append when consented, never raising `photo_count`), reject `(photo, student, box)` pair, dismiss face box.
    - **Enrolment & Privacy:** toggle `face_consent`, inspect Reference Gallery, inspect candidate faces on an enrolment image (supporting multi-face crop selection + quality gate errors), commit enrolment portrait into `classroom_photos/enrolments/`, remove individual reference (permanently unlinking enrolment file), and **Forget face data** (permanently unlinking enrolment files, demoting face tags to *was a face tag*, purging `FaceCache`).
    - **Analysis Jobs:** get Activity face suggestions (`clear` chips + top-3 `review` queue + `local_face_jobs` status), start/pause/resume analysis, trigger post-sync `FaceCache` reconciliation.
    - **Semester Photo Reports:** get overview (stats, category counts, `Used` activities, students, dismissible notices), list student report photos by Activity/category, select/unselect photo (`allow_over_limit` flag for 4th-photo confirmation), set/clear **Done ✓**, dismiss notices, export reports, export selected parent batch.
  - Regenerate `src/lib/bindings.ts` via Specta.
  - Add safe path-validated local image & thumbnail serving for `classroom_photos/` (`photos/`, `covers/`, `avatars/`, and explicit enrolment inspection for `enrolments/`), plus Tauri commands for macOS **Reveal in Finder** and **Copy Files to Clipboard** (`NSPasteboard` file URLs for pasting parent album selections straight into WeChat Desktop or browser uploaders).
  - Hook `vault_db_watcher` so Desktop Photo Activities, Students, and Semester Photo Reports refresh automatically after LAN sync while invoking `reconcile_face_cache`.

### 3. Desktop Svelte 5 UI (`src/`)

- **Workspace Integration:**
  - Extend Phase 2's `Classroom` top-tab bar to `Daily Log | Photo Activities | Students | Reports` (with `Monthly Narrative | Semester Photo` sub-tabs under `Reports`) and extend the `classroom` Svelte 5 rune store + Vim `g`-chords (`g p` Photo Activities) / Command Palette navigation.
  - Keep everyday headers free of Class name clutter; auto-select the active **Semester** silently by date and show a subtle Semester selector only when >1 unarchived Semester exists (with `+ New Semester…` / `Manage Semesters…` tucked quietly inside `Manage Class ⋯ → Semesters`, plus a 1-click zero-Semester setup card when none exist).
- **`Photo Activities` View:**
  - Activity list grouped/filterable by category (*All* / *English* / *IB* / *Art*), showing an `Unassigned (N)` banner/view **only when `N > 0`** for batch filing/deletion.
  - Inside an Activity — **Two-Pane Split:**
    - **Left Activity Roster Rail:** Missing (`0`) students surfaced/highlighted clearly (`Missing only` toggle), click any student row to filter the photo grid to that child (click again for `All`), manual `− count +` steppers, tagged count badges, and upward-only **`Sync count ↑`** button at the bottom.
    - **Right Photo Grid + Collapsible Review Tray:** Drag-and-drop import overlay + `+ Import Photos`, subtle CoreML progress bar (`Pause` / `Resume`), collapsible **Review Suggestions** bar (face crop + top-3 chips + `Not listed` + `Dismiss`), photo cards with confirmed tag pills and one-tap **`Name ✓`** chips (with `×` reject).
    - **Ephemeral "Pick for Parents" Mode:** Toggleable multi-select bar on the Activity grid. Checking any photo (including multi-student group shots) live-marks every tagged child on the Left Roster Rail as covered in the album (`Album picks: K / M kids covered`), highlighting uncovered photographed kids so clicking one jumps straight to their photos; one-click **Export Selected to Folder…**, **Copy to Clipboard**, and **Clear selection**.
    - **Lightbox Modal:** Full photo with face bounding boxes, manual tag checklist, `★ Semester Report` toggle (when Activity has a category), `Set as Cover`, `Move to Activity / Unassigned`, and Trash delete.
- **`Students` View (Phase 2 Inspector Extended):**
  - Add subtle `Enrolled · N` / `Consent off` status pills on student rows and an **On-Device Face Matching** card inside Phase 2's slide-over **Student Inspector** drawer (`face_consent` toggle, 20-slot Reference Gallery with `Enrolment` vs `From photo` badges, `+ Add Enrolment Photo` with quality-gate feedback and multi-face crop chooser, individual remove, and confirmed **Forget face data…** warning that enrolment files are permanently unlinked rather than moved to Trash).
- **`Reports → Semester Photo` Sub-Tab:**
  - Top **Class Coverage Overview** (stats bar, *English* / *IB* / *Art* counts, collapsible **Used activities** card, status filter pills `All | Not Ready | Ready | Not Done | Ready, not Done | With one photo | Done`, dismissible `photo_report_notices`, and **Export Reports…** modal matching `checklist`).
  - Clicking any student opens their focused 2-category picker with a **Class Stepper** (`← Student (i of N) →`, mirroring Phase 2's Monthly Narrative Report Studio), enforcing 2 different categories × 2–3 photos = **Ready**, confirmation modal for a 4th photo, and manual **Mark Done ✓**.

### 4. `cubby-ffi` UniFFI Bridge, iPhone Companion & Free-Account Import (`crates/cubby-ffi`, `ios/`)

- **UniFFI Exports (`crates/cubby-ffi`):**
  - Export Swift-ergonomic Photo Coverage & `FaceCache` operations on `CubbyMobileEngine` (all executed via `run_blocking` off `MainActor`), opening the device-local `FaceCache` outside the iOS **Vault** directory (excluded from iCloud backups alongside private vault storage):
    - Semester listing & silent active-Semester resolution (+ minimal zero-Semester creation when unpaired).
    - Photo Activity list, create, basic edit (`name`, `date`, `category`), set cover photo (`classroom_photos/covers/`), Activity detail (roster counts, tagged counts, photos, manual `photo_count` adjustment, upward-only `Sync count ↑`).
    - Batch Classroom Photo import (from local copied files), Unassigned list & move-to-Activity, photo delete, manual tag toggle, face suggestion query (`clear` chips + top-3 `review` queue), accept face chip / review pick (with automatic quality/dedup/cap Reference Gallery append), reject pair, dismiss box.
    - FaceCache read/write primitives for the iPhone CoreML background actor (claim next unanalysed photo / checkpoint cursor / store filtered face embeddings & unreadable reasons / run pure-Rust matcher against local `FaceCache` / run post-sync `reconcile_face_cache` purge).
    - Read-only Student face-enrolment status & per-category Semester report coverage counts, plus `select/unselect` for the optional `★ Report` star on categorized Activity photos.
  - Rebuild `CubbyCore.xcframework` via `scripts/verify-ios.sh --rebuild-xcframework`.
- **iPhone `Class → Photos` UI & Responsive Background CoreML (`ios/`):**
  - Add the `Photos` segment to Tab 2 (`Class`: `Notes | Photos | Roster`) with zero Class name clutter and a quiet Semester switcher only when >1 unarchived Semester exists.
  - Show `Unassigned (N)` only when `N > 0` (multi-select move to Activity or delete), `+ New Activity`, and Activity cards with cover thumbnails and coverage counts.
  - Inside an Activity:
    - Top horizontal **Missing / Roster Strip** (kids with `0` surfaced first; tap a child to filter photos; open `Roster` sheet for full `−/+` steppers and `Sync count ↑`).
    - Collapsible inline 1-card **Review** banner right above the photo grid when borderline faces exist (`top-3` chips, `Not listed`, `Dismiss`), plus one-tap **`Name ✓`** chips (and `×` reject) on photo cards.
    - **Ephemeral "Pick for Parents" Mode:** Toggle multi-select on the photo grid; roster strip live-updates which kids are covered (including group photos) and one tap opens the native **iOS Share Sheet** (`UIActivityViewController`) with all selected photos.
    - Photo Detail sheet: face boxes, manual tag toggles, **Set as Cover**, move/delete, and optional **★ Report** toggle (when categorized).
  - Run `CubbyFaceCoreML` inside a dedicated Swift background actor (`Task.detached(priority: .utility)`), never blocking `MainActor`, throttling UI refreshes, checkpointing `FaceCache.local_face_jobs` on background/cancel, auto-pausing under `ProcessInfo.processInfo.isLowPowerModeEnabled` or `thermalState >= .serious`, and running post-sync `reconcile_face_cache` after every `SyncStore` sync completion.
  - Extend `Class → Roster → Student Detail` with read-only enrolment status (`Face matching: Enrolled · N refs` / `Off`) and compact Semester category coverage counts (*English / IB / Art*).
- **Free-Apple-Account-First iPhone Photo Import (`ios/`):**
  - **In-app `PhotosPicker`:** Primary multi-select photo import directly inside `Class → Photos` and inside any Activity (zero special entitlements).
  - **`CFBundleDocumentTypes` + `.onOpenURL`:** Register image & document types on `CubbyApp/Info.plist` (`LSSupportsOpeningDocumentsInPlace = NO`) so **"Cubby"** appears in *"Open in / Copy to"* from WeChat, Files, and Mail on Free Personal Teams. Non-images route directly to **Cubby Inbox**; images pop a clean in-app sheet choosing **`Classroom Photos` (recent Activities + `Unassigned`)** vs **`Cubby Inbox`**, then trigger local CoreML analysis.
  - **`AppIntents` (`ImportClassroomPhotosIntent`):** Native Swift `AppIntent` compiled inside `CubbyApp` accepting `[IntentFile]` images + optional Activity target (zero extension target, zero App Groups), enabling a 1-step Apple Shortcut in the Photos.app Share Sheet for multi-photo imports on a Free Personal Team.
  - **Optional `CubbyShareExtension` (Paid Team / Simulator):** Extend `ShareStagingManifest` (backwards-compatible v2 optional `destination`: `inbox` vs `classroomPhoto(activityId)`), write a lightweight recent-Activities JSON snapshot from `CubbyApp` into the App Group container when available, show the pure-Swift destination picker for image-only shares (preserving zero-tap Inbox for non-images), and degrade cleanly with zero errors when App Groups are absent.

### 5. Non-Biometric Read-Only MCP Surface (`crates/cubby-core`, `ios/`)

- Extend `get_vault_overview` / `vault://overview` with lightweight non-biometric `photo_coverage` counts (active Semester name, Activity count, Unassigned photo count, Semester photo reports Ready/Done counts).
- Add two strictly read-only (`readOnlyHint: true`, `destructiveHint: false`) non-biometric tools across both desktop stdio MCP and iOS `McpMode::EmbeddedMobile` (with friendly iPhone activity pill labels):
  - `list_photo_activities`: returns activity IDs, names, dates, categories, manual `photo_count` summaries, and names of missing (`photo_count == 0`) students for the active or requested **Semester**.
  - `get_semester_photo_report_summary`: returns per-student category counts (*English*, *IB*, *Art*), `ready` / `done` flags, and which categories are missing for the active or requested **Semester**.
- **Explicitly excluded from MCP:** all photo paths/filenames/URLs/image payloads, `face_consent`, face boxes, **Photo Tags**, **Reference Gallery**, rejections/dismissals, `FaceCache`, and any Photo Coverage write or delete operations.

---

## Testing Decisions

Good tests verify observable **Vault**, `FaceCache`, CoreML, export, UI, and MCP behavior through real public seams — never asserting private SQL details or emulating Rust domain logic in TypeScript or Swift fakes ([ADR-0004](../../docs/adr/0004-specta-ipc-contract-and-rust-backed-tests.md), [ADR-0016](../../docs/adr/0016-native-swiftui-ios-companion-and-embedded-mcp.md)).

1. **`cubby-core` (Rust — `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer cargo test`):**
   - **Protocol & Orchestrator seam (real `Vault` + real temp `FaceCache` + `FakeFaceInferencePort` + `FakeTrashAdapter`):**
     - Silent active-Semester resolution, Semester delete guard, Activity create/update/category-guard/non-destructive delete, upward-only `Sync count ↑`, tag provenance without bumping `photo_count`, quality-gated Reference Gallery auto-append, IoU-matched rejections/dismissals, resumable `local_face_jobs` pause/resume + unreadable-file skip, **Forget face data** (verifying permanent unlink rather than `FakeTrashAdapter`, tag demotion to *was a face tag*, and `FaceCache` purge both locally and after peer sync).
     - Exact Semester Photo Report export (`copy_reports` folder/filename layout, `Done`/`Ready`/`All` scope, merge/overwrite, missing-source reporting, warnings-first sorting) and single-album batch export (`copy_into` collision suffixes).
   - **MCP seam (`LocalDesktop` + `EmbeddedMobile`):** Verify `list_photo_activities`, `get_semester_photo_report_summary`, and `get_vault_overview` photo counts return accurate non-biometric coverage/gap data and assert complete absence of photo paths, image payloads, biometric fields, and Photo Coverage mutation/delete tools.
2. **CoreML Parity & Shared Swift Module (`scripts/verify-ios.sh --rebuild-xcframework --ios-sim`):**
   - **Real CoreML tests (`CubbyFaceCoreMLTests` via Swift Testing `@Test` on macOS):** Run bundled `YuNet.mlpackage` + `SFace.mlpackage` on real fixture face images (including EXIF-rotated portraits and blurry/small reject fixtures) to verify deterministic detection boxes, 5-point alignment, sharpness gating, L2-normalized 128-d embeddings, and same-person > different-person cosine separation.
   - **iOS Companion tests (`CubbyAppCoreTests` & `CubbyShareExtensionTests` via Swift Testing `@Test`, parallel suites, per-test temp dirs, real `CubbyCore.xcframework`):**
     - `ClassPhotosStore` against real local vaults: Activity create/edit/Set as Cover, Unassigned filing, one-tap `Name ✓` accept (manual count untouched), Review Queue dismiss/reject, ephemeral Parent Album selection coverage tracking across group photos, background CoreML pause/resume/thermal throttling, and post-sync `FaceCache` purge.
     - Free-Team import routing (`onOpenURL` non-image → Inbox vs image → Classroom Photos sheet, `ImportClassroomPhotosIntent` execution) and `CubbyShareExtension` v2 manifest routing + graceful no-App-Group degradation.
3. **Desktop Svelte 5 (`npm run check` + `npm test`):**
   - **Real `StdioVaultClient` UI integration tests:** Quiet active-Semester auto-selection & zero-Semester card, two-pane `Photo Activities` (Roster student filter, manual `−/+`, upward-only `Sync count ↑`, `Name ✓` chips, Review Queue, ephemeral "Pick for Parents" multi-student coverage counter + export/copy actions, Lightbox), `Students` Inspector face enrolment + **Forget face data** confirmation, `Reports → Semester Photo` overview + Class Stepper + 4th-photo confirmation + Export modal, and `vault_db_watcher` live refresh.

---

## Out of Scope

- Legacy standalone `fieldnotes.db` and Photo Coverage `vault.db` + `assets/` one-time desktop migration importer (Phase 4).
- **Classroom Storage** management and **Semester** photo archiving/pruning controls for reclaiming iPhone storage across multi-year archives (Phase 4).
- Persisting or syncing temporary "Pick for Parents" album selections inside `vault.db`.
- Toggling `face_consent`, uploading manual enrolment portraits, running **Forget face data**, or signing off/exporting full **Semester Photo Reports** from iPhone (kept on MacBook).
- Any cloud ML API, model downloading at runtime, or syncing raw embedding vectors over LAN.

---

## Further Notes

- Canonical Classroom & Photo Coverage vocabulary is already established in [GLOSSARY.md](../../GLOSSARY.md) under **Classroom** (no new glossary terms required).
- Foundational specs: [Phase 1 Spec](../unified-classroom-hub-phase-1/spec.md) and [Phase 2 Spec](../unified-classroom-hub-phase-2/spec.md).
- Standalone Photo Coverage reference verified for exact Semester Report rules and export layout (`copy_reports`, `copy_into`, `safe_name`, `allow_over_limit`, `Used` activities, and status filters).
- Key ADRs: [ADR-0004](../../docs/adr/0004-specta-ipc-contract-and-rust-backed-tests.md), [ADR-0015](../../docs/adr/0015-zero-cloud-hlc-peer-sync.md), [ADR-0016](../../docs/adr/0016-native-swiftui-ios-companion-and-embedded-mcp.md), and [ADR-0019](../../docs/adr/0019-classroom-hub-biometric-separation-and-coreml.md) (updated with `CubbyFaceCoreML` + `cubby-face-worker` architecture).
