# Unified Classroom Hub — Phase 4: Legacy Migration Importer & Classroom Storage Archiving

Status: ready-for-agent

## Problem Statement

Phases 1–3 ([Phase 1](../unified-classroom-hub-phase-1/spec.md), [Phase 2](../unified-classroom-hub-phase-2/spec.md), [Phase 3](../unified-classroom-hub-phase-3/spec.md)) bring **FieldNotes** observations/reports, **Photo Coverage** activities/reports, and on-device CoreML face tagging into **Cubby** across macOS, iPhone, and safe MCP boundaries. Two operational barriers still stand between a real teacher adopting Unified Classroom Hub as their daily system of record and running it sustainably for years:

1. **Legacy data trapped in two standalone apps:** Existing production data lives across standalone **FieldNotes** (`fieldnotes.db`, with **Classes**, **Students**, **Learning Domains**, **Observations**, **Quotes**, **Milestones**, **Unsorted Notes**, **Monthly Reports**, **Collation Groups**, and durable unfold overrides) and standalone **Photo Coverage** (`PhotoVault/vault.db` + `assets/`, with **Semesters**, **Photo Activities**, **Activity Rosters**, **Classroom Photos**, **Photo Tags**, **Photo Report Selections**, **Done** sign-offs, student avatars, and opt-in **Reference Galleries**). Both databases reference the same classroom roster under completely separate integer IDs, run in SQLite WAL mode (with uncheckpointed `-wal` pages), and must be merged cleanly into one unified **Class** without mutating the live standalone files or leaking raw ONNX face embeddings into `vault.db` (`ADR-0019`).
2. **Multi-year photo storage growth across iPhone and Mac:** Even a single active semester of classroom photography exceeds 500 MB–2+ GB. Without archive-aware blob sync and storage reclamation, iPhone's local **Vault** would retain and re-download every past semester's photos forever (and MacBook's **Vault** would grow unbounded over 3–5+ school years), yet simply deleting database rows would destroy historical **Activity Rosters**, **Photo Tags**, **Photo Report Selections**, and **Done** sign-offs.

## Solution

Deliver two cohesive desktop and mobile lifecycle capabilities on top of Phases 1–3:

1. **One-Time Desktop Legacy Migration Importer:** A guided desktop wizard (reachable from **Settings**, `Classroom → Students → Manage Class ⋯`, and the empty first-run **Classroom** card) that accepts standalone **FieldNotes** (`fieldnotes.db`), standalone **Photo Coverage** (`PhotoVault/`), or **both together in one pass**. It reads legacy SQLite files strictly via WAL-safe temporary copies (never locking, modifying, or checkpointing the live files), previews a dry-run **Student Match Review** table merging both rosters into one target **Class**, preserves opt-in `face_consent` and capped **Reference Gallery** pointers behind an explicit confirmation toggle while dropping all raw ONNX embedding vectors (`ADR-0019`), maps every FieldNotes and Photo Coverage entity losslessly in a single atomic transaction with SHA-256 blob verification, and uses deterministic UUIDv5 IDs so accidental re-runs safely skip already-imported records without overwriting post-import edits.
2. **Two-Tier Classroom Storage Management & Semester Archiving/Pruning:** Separate **Offloaded Photos** (reversible device-local iPhone eviction for archived **Semesters**) from **Pruned Photos** (Vault-wide Mac **Export & Prune** backed by a synced `classroom_photos.file_pruned` tombstone in migration `0011`), while always keeping tiny `avatars/`, `covers/`, and `enrolments/` folders intact. iPhone automatically skips archived and pruned photos during both fresh pairing bootstrap and incremental LAN sync (`SYNC_PROTOCOL_VERSION` stays `1`), auto-offloads archived semesters after verified MacBook sync (with a device-local toggle and unpaired/unsynced safety refusal), and automatically re-downloads non-pruned photos if a **Semester** is later unarchived. Both Mac and iPhone expose a clear **Classroom Storage** breakdown and **Clear Local Face Cache** action, while keeping all import and storage-pruning operations strictly excluded from MCP.

> **Rust / FFI / Persisted Vault Schema Scope Callout:** Phase 4 touches:
> - **Persisted Vault schema (`crates/cubby-core`):** Additive SQLite migration `0011_classroom_photo_pruning.sql` adding `file_pruned INTEGER NOT NULL DEFAULT 0 CHECK (file_pruned IN (0, 1))` to `classroom_photos`, updating `classroom_photos` HLC sync triggers, `sync/schema.rs`, `sync/apply.rs`, `sync/blobs.rs`, and `sync/tests.rs` per [adding-persisted-entities.md](../../docs/agents/adding-persisted-entities.md).
> - **Rust core (`crates/cubby-core`) & Desktop IPC (`src-tauri/`):** WAL-safe legacy migration engine, Classroom Storage accounting, Mac Semester Archive Exporter, Mac Prune workflow, iPhone-safe Local Offload engine, desktop session protocol ops, Specta `src/lib/bindings.ts` regeneration, and native path pickers / Finder reveal.
> - **FFI & iOS (`crates/cubby-ffi`, `CubbyCore.xcframework`, `ios/`):** Archive-aware `PeerSyncClient` bootstrap/incremental blob filtering and post-sync auto-offload, UniFFI storage/offload/availability exports (requiring `scripts/verify-ios.sh --rebuild-xcframework`), iPhone `Settings → Classroom Storage` UI, and calm Offloaded/Pruned photo placeholders.
> - **Domain Docs Deliverables:** Add **Offloaded Photo** and **Pruned Photo** to [GLOSSARY.md](../../GLOSSARY.md) under **Classroom**, and record `docs/adr/0020-classroom-photo-offloading-and-pruning.md` documenting this extension to `ADR-0015`.

---

## User Stories

### One-Time Desktop Legacy Migration Importer

1. As a teacher migrating from standalone **FieldNotes** and **Photo Coverage**, I want a single guided desktop import wizard (accessible from **Settings**, `Classroom → Students → Manage Class ⋯`, and the empty first-run **Classroom** setup card) that auto-detects the default macOS paths (`~/Library/Application Support/FieldNotes/fieldnotes.db` and `~/Documents/PhotoVault`) and lets me import **FieldNotes** alone, **Photo Coverage** alone, or **both together in one pass**, so that both apps merge cleanly into one unified **Class**.
2. As a teacher with live legacy apps still installed on my Mac, I want the importer to copy legacy SQLite databases together with their `-wal` and `-shm` sidecars into a private temporary directory before reading them, so that uncheckpointed WAL data (such as `PhotoVault/vault.db-wal`) is read 100% completely while the original live databases are never touched, locked, or checkpointed.
3. As a teacher whose standalone **FieldNotes** and **Photo Coverage** databases hold the same students under different IDs, I want a dry-run **Student Match Review** step before anything is written—automatically matching students case-insensitively by name across sources and any chosen existing **Class**, while letting me manually remap or create a new **Student** for any edge case—so that I never end up with duplicate children.
4. As a teacher preserving my **FieldNotes** history, I want the importer to migrate all **Classes**, **Students** (preserving pronouns, `avatar_color`, active status, and `nickname` → `aliases_json`), `coverage_radar_target`, **Learning Domains** (merging case-insensitively into **Vault** domains and preserving color tokens), **Observations** (preserving `is_quote`, `is_milestone`, `starred`, `context_text`, multi-student and whole-class links, and timestamps), unresolved **Unsorted Notes** (`inbox_items` with `resolved_at IS NULL` only), **Monthly Reports** (`YYYY-MM` mapped to explicit month-start/month-end windows and human period labels), **Collation Groups** (**Progressions** with summaries and **Duplicate Clusters**), and durable unfold overrides (synthesizing a `todo` **Monthly Report** if orphan collation rows exist without a report row), plus seeding editable starter **Report Sections** for newly created **Classes**.
5. As a teacher preserving my **Photo Coverage** history, I want the importer to migrate **Semesters** (matching existing **Semesters** case-insensitively or creating them), **Photo Activities** (mapping *English* / *IB* / *Art* categories and optional covers), **Activity Rosters** (exact manual `photo_count` values), **Classroom Photos** (copied into `classroom_photos/photos/` with SHA-256 verification), student avatars (`classroom_photos/avatars/`, supporting `.jpg`, `.HEIC`, `.png`, `.webp`), **Photo Tags** (preserving provenance and normalized face boxes), **Photo Report Selections**, **Done** sign-offs, and **Report Notices**, while warning about and skipping any missing legacy files rather than aborting the whole migration (and offering optional import to **Unassigned** if `PhotoVault/inbox/` contains images).
6. As a teacher respecting student biometric privacy (`ADR-0019`), I want the dry-run preview to show an explicit toggle (**on by default** when legacy opted-in students exist) to preserve legacy `face_consent`, copy enrolment portraits into `classroom_photos/enrolments/`, and import **Reference Gallery** pointers (trimming any student over 20 references cleanly to `GALLERY_CAP = 20`, keeping enrolment portraits first then newest photo refs), box-keyed `face_rejections`, and `face_dismissals`—while **never** importing raw ONNX embedding vectors into `vault.db` (letting CoreML populate each device's local `FaceCache` on demand). If I uncheck that toggle, all photos and tags still import with `face_consent = 0` and face-bound tags demoted to *was a face tag*.
7. As a teacher worried about partial failures or accidental double-imports, I want the commit to run atomically (rolling back SQLite and deleting newly copied blobs on any I/O or SQL error) and derive deterministic UUIDv5 IDs per legacy source fingerprint + record so re-running the wizard previews `New` vs `Already imported (skipped)` counts and never duplicates records or overwrites post-import **Cubby** edits.

### Classroom Storage Management & Semester Archiving/Pruning

8. As a teacher finishing a school **Semester**, I want to **Archive** (or later **Unarchive**) any **Semester** from Mac's **Classroom Storage** panel or `Manage Class ⋯ → Semesters`, keeping all historical **Photo Activities**, **Activity Rosters**, **Photo Tags**, **Photo Report Selections**, **Done** sign-offs, **Observations**, and **Monthly Reports** intact across Mac and iPhone.
9. As a teacher with limited iPhone storage, I want iPhone to automatically skip downloading **Classroom Photos** belonging to archived **Semesters** (and any Vault-wide **Pruned Photos**) during both fresh pairing bootstrap and incremental LAN sync, while always retaining tiny student `avatars/`, activity `covers/`, and `enrolments/` portraits so historical screens remain recognizable and looping students keep their enrolment portraits.
10. As a teacher syncing my iPhone after archiving a **Semester** on Mac, I want iPhone to **auto-offload** local photo files for archived **Semesters** at the end of a successful LAN sync (default ON, with a device-local *"Auto-offload archived semesters"* toggle and manual **Offload** controls in iPhone **Settings → Classroom Storage**)—while strictly refusing to offload any photo if the iPhone is unpaired or has unsynced local ops/blobs, and automatically re-downloading non-pruned photos if I later unarchive that **Semester** on Mac.
11. As a teacher managing a MacBook **Vault** across multiple school years, I want an explicit **Export & Prune Photos…** workflow on Mac for any archived **Semester** that:
    - Guides me through an optional first step to **Export Semester Archive to Folder…** (`<Safe Semester>/<Safe Activity>/<original filenames>` plus optional `<Safe Semester>/Semester Reports/`), with a *"Skip export — I already have a backup"* bypass;
    - Lets me choose **Prune all photos in this Semester** (default, 100% reclamation) or **Prune unselected photos only (keep Semester Report Selections)** (preserving chosen semester report photos inside **Cubby** while reclaiming ~80%+ of raw activity shots);
    - Moves pruned Mac files to **reversible macOS Trash** (never touching **Unassigned** photos), marks those `classroom_photos` rows `file_pruned = 1`, cleans up dangling photo-backed `face_references` for the pruned photos (keeping all `enrolments/` portraits, `face_consent`, **Photo Tags**, **Activity Rosters**, and **Photo Report Selections** untouched), purges their `FaceCache` entries, and syncs `file_pruned = 1` so paired iPhones automatically remove their local copies too.
12. As a teacher inspecting disk usage on Mac or iPhone, I want a clear **Classroom Storage** view in **Settings** (also linked from Mac's `Manage Class ⋯ → Semesters`) breaking down storage by **Classroom Photos per Semester** (active/archived status, photo counts, on-disk bytes, offloaded/pruned counts), **Unassigned Photos**, **Avatars & Covers**, **Enrolment Portraits**, **Assets & Inbox**, and device-local **Face Cache**—plus a one-click **Clear Local Face Cache** button that reclaims local embedding SQLite space without affecting `vault.db`, `face_consent`, or **Reference Galleries**.
13. As a teacher browsing an archived **Semester** whose photos have been offloaded or pruned, I want **Photo Activities** to remain readable with their cover photo, **Activity Roster** counts, **Photo Tags**, and **Photo Report Selections**, while **Offloaded Photos** on iPhone show a calm *"Archived on MacBook"* placeholder and **Pruned Photos** on both devices show *"Archived externally"* (disabling image-only actions like Share, Pick for Parents, Set as Cover, Export, and Face Analysis cleanly).
14. As a teacher relying on desktop MCP and iPhone's embedded **Gemini**, I want the **Legacy Importer**, **Semester archiving**, **Mac Export & Prune**, and **iPhone Local Offload / Clear Face Cache** completely excluded from MCP so an AI assistant can never trigger bulk imports or storage pruning.

---

## Implementation Decisions

> All implementation builds strictly on the behavioral contracts of [Phase 1](../unified-classroom-hub-phase-1/spec.md), [Phase 2](../unified-classroom-hub-phase-2/spec.md), and [Phase 3](../unified-classroom-hub-phase-3/spec.md). Follow [adding-persisted-entities.md](../../docs/agents/adding-persisted-entities.md), [docs/standards/rust.md](../../docs/standards/rust.md), [docs/standards/svelte.md](../../docs/standards/svelte.md), and [docs/standards/ios.md](../../docs/standards/ios.md).

### 1. Persisted Vault Schema Migration `0011_classroom_photo_pruning.sql` & Sync Engine (`crates/cubby-core`)

Complete every step in [adding-persisted-entities.md](../../docs/agents/adding-persisted-entities.md):

- **Migration `0011_classroom_photo_pruning.sql`:**
  - Preserve released migrations `1–10`. Register version `11` in `crates/cubby-core/src/vault/migrations.rs`.
  - Add column on `classroom_photos`:
    ```sql
    ALTER TABLE classroom_photos
        ADD COLUMN file_pruned INTEGER NOT NULL DEFAULT 0 CHECK (file_pruned IN (0, 1));
    ```
  - Drop and recreate `classroom_photos` HLC sync triggers (`trg_sync_classroom_photos_insert`, `trg_sync_classroom_photos_update`, `trg_sync_classroom_photos_delete`) so `row_json` includes `'file_pruned', NEW.file_pruned` (matching `0009_peer_sync.sql` / `0010_classroom_hub.sql` trigger patterns verbatim).
  - Existing rows backfill cleanly to `file_pruned = 0` with zero outbox churn on upgrade.
- **Sync Schema & Remote Application (`crates/cubby-core/src/vault/sync/`):**
  - Update `classroom_photos` entry in `TABLE_SCHEMAS` (`sync/schema.rs`) to include `file_pruned` and update `TableExercise` in `sync/tests.rs`.
  - In `sync/apply.rs`: when applying a remote `classroom_photos` upsert whose `file_pruned == 1` (whether transitioning `0 → 1` on an existing row or inserting a newly synced pruned row), remove any local on-disk file at `relative_path` (routing through `TrashAdapter` on Mac or direct unlink on iOS if present, ignoring `NotFound` cleanly) and record the photo ID so post-sync `reconcile_face_cache` purges its local `FaceCache` rows.
  - Preserve `file_pruned = 1` cleanly across photo moves (`activity_id` → another activity or `NULL` / **Unassigned**) and non-destructive **Photo Activity** deletion; deleting a `classroom_photos` row whose `file_pruned == 1` deletes the DB row without failing on a missing file.
- **Archive- & Prune-Aware Blob Manifest (`crates/cubby-core/src/vault/sync/blobs.rs`):**
  - Update `query_recorded_blob_manifest` so `classroom_photos` queries `WHERE file_pruned = 0` everywhere (both Mac and iPhone never include pruned photos in `BootstrapManifest`, `list_recorded_blob_manifest`, or `missing_blob_entries`).
  - Add an explicit mobile-policy helper (e.g., `BlobRetentionPolicy { exclude_archived_semesters: bool }` / `Vault::missing_blob_entries_with_policy(...)` / `Vault::filter_manifest_for_policy(...)`):
    - When `exclude_archived_semesters == true`, exclude `classroom_photos` rows whose `activity_id` joins to `photo_activities` → `semesters` with `semesters.archived = 1`.
    - **Never** exclude `Unassigned` photos (`activity_id IS NULL`), `classroom_photos/avatars/`, `classroom_photos/covers/`, `classroom_photos/enrolments/`, curriculum `assets/`, or `inbox/`.
  - Keep `SYNC_PROTOCOL_VERSION = 1`: `PeerSyncClient` already installs the `VACUUM INTO` snapshot into `vault.db` before downloading bootstrap blobs, so it queries the newly installed `vault.db` locally to filter out archived-semester photos before fetching a single blob over LAN.

### 2. One-Time Legacy Migration Engine (`crates/cubby-core`)

Implement a dedicated, pure-Rust module (e.g., `crates/cubby-core/src/vault/legacy_import.rs`) behind explicit **Preview (dry-run)** and **Execute (commit)** APIs:

- **WAL-Safe Strictly Read-Only Source Access:**
  - Before opening either `fieldnotes.db` or `PhotoVault/vault.db`, create a private temporary directory and copy the main `.db` file together with its `-wal` and `-shm` sidecar files (if present), then open the **temp copy** in SQLite. Never open, lock, write to, or checkpoint the user's live legacy files. Clean up the temp directory on drop.
  - Validate expected source schema signatures cleanly (e.g., FieldNotes tables `classes`/`students`/`observations`; Photo Coverage tables `semesters`/`activities`/`photos`/`roster`), returning clear domain validation errors if the user points at the wrong file or folder.
- **Deterministic Source Fingerprinting & Re-Run Idempotency:**
  - Compute a stable fingerprint per legacy database (e.g., SHA-256 over canonicalized root metadata: FieldNotes sorted `(class.name, class.created_at)` + first student/observation timestamps; Photo Coverage sorted `(semester.name, activity.date, activity.name)` + earliest photo `content_hash`) and derive deterministic UUIDv5 IDs (`Uuid::new_v5(&LEGACY_IMPORT_NS, format!("{app}:{fingerprint}:{table}:{legacy_id}"))`) for imported entities.
  - For entities matched to existing **Vault** records (**Target Class**, matched **Students**, case-insensitively matched **Semesters** and **Learning Domains**), reuse the existing **Vault** UUID.
  - On dry-run preview and commit, detect existing UUIDv5 rows (and for `classroom_photos`, also detect an existing photo in the same target activity with identical `content_sha256`), classifying them as `already_imported_skipped` and **never** overwriting post-import **Cubby** edits.
- **Dry-Run Preview & Student Match Planning:**
  - Accept `{ fieldnotes_db_path: Option<PathBuf>, photo_vault_dir: Option<PathBuf>, target_class: TargetClassChoice (CreateFromFieldNotes | CreateNew { name, academic_year } | ExistingClass(class_id)), student_mappings: Vec<StudentMappingOverride>, preserve_face_consent: bool, import_photovault_inbox: bool }`.
  - Auto-match **FieldNotes** students, **Photo Coverage** students, and existing target-**Class** students case-insensitively on `short_name` / `full_name` / `name`, surfacing the unified **Student Match Review** plan (showing merged attributes: pronouns from FieldNotes, avatar & `face_consent` from Photo Coverage, unmatched students defaulting to create-new, plus any name collisions or missing asset files).
  - Surface exact counts (`new` vs `skipped`), estimated copied media bytes, missing source file warnings, legacy opted-in student count (`preserve_face_consent` defaults to `true` when Photo Coverage has ≥ 1 student with `face_consent = 1`), and any images found in `PhotoVault/inbox/`.
- **FieldNotes Exact Translation Rules:**
  - **Classes:** Import all FieldNotes classes (attaching Photo Coverage's flat roster to the chosen target Class, defaulting to FieldNotes' active class). Map `app_settings.coverage_radar_target` (parsed `>= 1`, default `3`) onto imported classes. Auto-seed Phase 2's editable starter **Report Sections** (*Overview*, *Social & Self-Help*, *Motor Skills*, *Language & Inquiry*) for any newly created **Class**.
  - **Students:** Map `full_name`, `short_name`, `nickname` → `aliases_json` (`[trimmed_nick]` if non-empty else `[]`), `pronouns`, `avatar_color`, `active`, `created_at`, `updated_at`. When merged with Photo Coverage, preserve FieldNotes' pronouns/aliases/timestamps alongside Photo Coverage's avatar & `face_consent` (if enabled), keeping `active = 1` if active in either source (or preferring FieldNotes if explicitly archived — follow merged student status rule cleanly, showing final status in preview).
  - **Learning Domains:** Match `domain_tags.name` case-insensitively against Vault `learning_domains` (reusing Cubby's 6 deterministic starter domains); create any custom domains preserving `color_token`.
  - **Observations & Links:** Preserve `raw_text`, `is_quote`, `is_milestone`, `starred`, `context_text`, `observed_at`, `created_at`, `updated_at`, `observation_students` (including 0-student whole-class observations), and `observation_domains`.
  - **Unsorted Notes:** Import **only** `inbox_items` where `resolved_at IS NULL` into `unsorted_notes` (preserving `raw_text`, `source`, `captured_at`). Ignore already-resolved rows.
  - **Monthly Reports, Collation Groups & Overrides:**
    - Convert `reports.month` (`YYYY-MM`) to `period_start = YYYY-MM-01`, `period_end = YYYY-MM-<last_day>` (accounting for leap years), and `period_label = "<Month Name> <YYYY>"` (falling back safely if an unexpected format appears).
    - Import `reports` (`status`, `draft_text`, `teacher_edited`, `updated_at`) and `report_observations`.
    - Before inserting `collation_groups` and `collation_observation_overrides`, scan for any `(student_id, month)` key present in either table that lacks a `reports` row; synthesize a deterministic `monthly_reports` row (`status = 'todo'`, empty `draft_text`, `teacher_edited = 0`) for that `(student_id, month)` so every **Progression**, **Duplicate Cluster**, `collation_group_observations` link, and durable unfold override imports losslessly under Cubby's `monthly_report_id` foreign key.
- **Photo Coverage Exact Translation Rules:**
  - **Semesters & Categories:** Match `semesters.name` case-insensitively against Vault `semesters` (or create preserving `start_date`, `end_date`). Map `categories.name` case-insensitively (`English` → `'english'`, `IB` → `'ib'`, `Art` → `'art'`; unknown custom categories → `NULL` with a warning).
  - **Photo Activities & Activity Rosters:** Import into the target **Class** and mapped **Semester**, preserving `name`, `description`, `date` → `activity_date`, `category`, optional managed cover image (`activities.picture_path` → `classroom_photos/covers/<activity_id>/<token>/<filename>` with SHA-256), and exact manual `roster.photo_count` values into `activity_rosters`.
  - **Classroom Photos & Avatars:**
    - Resolve each legacy relative path safely inside `<photo_vault_dir>/` (rejecting path traversal / symlinks). If a referenced file is missing on disk, record a warning and skip that file cleanly (skipping dependent tags/selections for a missing photo so FK integrity stays spotless).
    - Copy each photo into `classroom_photos/photos/<photo_id>/<safe_original_filename>`, computing and verifying SHA-256 and `size_bytes`, preserving `original_filename`, and setting `captured_at` from file mtime/EXIF fallback (`NULL` if unavailable) and `created_at` from activity date or file mtime.
    - Copy each student avatar (`students.picture_path`) into `classroom_photos/avatars/<student_id>/<token>/<filename>` with `avatar_sha256` (if the matched student does not already have an avatar in Cubby).
    - Optionally import image files found in `<photo_vault_dir>/inbox/` as **Unassigned** (`activity_id = NULL`) **Classroom Photos** when `import_photovault_inbox == true`.
  - **Photo Tags, Report Selections, Done & Notices:**
    - Import `photo_tags` preserving `source` (`manual`, `face chip`, `review queue`, `backfill`, `was a face tag`). When `preserve_face_consent == true` and the tag references a legacy `faces` row on that same photo, carry over the normalized `(box_x, box_y, box_w, box_h)` onto `photo_tags` (`face_box_*`). When `preserve_face_consent == false` and the tag had a `face_id` or face provenance (`face chip`/`review queue`/`backfill`), demote `source` to `'was a face tag'` and set `face_box_*` to `NULL`.
    - Import `report_selections` → `photo_report_selections`, `report_done` → `photo_report_done`, and `report_notices` → `photo_report_notices`.
  - **Biometric Separation & Reference Gallery (`ADR-0019`):**
    - **Never** read or persist `faces.embedding` BLOBs into `vault.db`.
    - When `preserve_face_consent == true`:
      - Preserve `students.face_consent` (`1` for legacy opted-in students; never downgrading an already-consented Cubby student).
      - For each consented student's legacy `face_references` (joining `faces`): separate enrolment-backed refs (`faces.student_id IS NOT NULL` + `faces.source_path`) from photo-backed refs (`faces.photo_id IS NOT NULL`). Prioritize enrolment portraits first, then newest photo-backed refs (`added_at DESC, face_id DESC`), capping cleanly to `GALLERY_CAP = 20` (reporting any trimmed overflow count in the preview/summary, e.g., Jesper's 21 → 20). Copy enrolment portrait files into `classroom_photos/enrolments/<face_ref_id>/<filename>` with SHA-256 and `enrolment_size_bytes`.
      - Import `face_rejections` (joining `faces` where `photo_id IS NOT NULL`) as normalized box-keyed rows in `face_rejections`.
      - Import dismissed photo faces (`faces.photo_id IS NOT NULL AND faces.dismissed = 1`) as normalized box-keyed rows in `face_dismissals`.
    - When `preserve_face_consent == false`: set imported students' `face_consent = 0` and skip enrolment files, `face_references`, `face_rejections`, and `face_dismissals`.
- **Transactional Atomicity & Failure Cleanup:**
  - Track every file path written under `classroom_photos/` during execution. Wrap all SQLite inserts in one transaction (letting normal HLC sync triggers fire so paired iPhones sync imported data cleanly). If any SQL or I/O error occurs, roll back the SQLite transaction and unlink every newly copied file + empty created subdirectories before returning the error.

### 3. Classroom Storage Accounting, Mac Export & Prune, and iPhone Local Offload (`crates/cubby-core`, `crates/cubby-ffi`)

- **Storage Breakdown Query (`Vault::classroom_storage_summary` + `FaceCache::disk_size_bytes`):**
  - Return structured byte & count metrics for both Mac and iPhone:
    - Per-**Semester** breakdown: `semester_id`, `name`, `start_date`, `end_date`, `archived`, `activity_count`, `total_photo_count`, `on_disk_photo_count`, `offloaded_photo_count` (`file_pruned == 0` and local file absent), `pruned_photo_count` (`file_pruned == 1`), `on_disk_bytes`, `report_selected_photo_count`, `report_selected_on_disk_bytes` (so Mac's Prune modal previews exact reclaimable bytes for both *Prune all* and *Keep Semester Report Selections*).
    - `unassigned_photo_count` & `unassigned_bytes`.
    - `avatars_bytes`, `covers_bytes`, `enrolments_bytes`.
    - `assets_bytes`, `inbox_bytes`, `vault_db_bytes`.
    - Device-local `face_cache_bytes` (summing `face_cache.db` + `-wal` + `-shm` outside the **Vault**).
- **Mac Export Semester Archive (`Vault::export_semester_archive`):**
  - Given `(semester_id, destination_dir, include_semester_reports: bool)`:
    - Export all non-pruned photos in that **Semester** into `<destination_dir>/<Safe Semester Name>/<Safe Activity Name>/<original_filename>` (applying `-2`/`-3` collision suffixes per activity folder, reusing Phase 3's `safe_name` sanitizer, skipping and listing missing sources).
    - When `include_semester_reports == true`, also invoke Phase 3's `copy_reports` (`scope: "all"`) into `<destination_dir>/<Safe Semester Name>/Semester Reports/` so the archive folder is self-contained.
    - Return exported file count, bytes copied, destination path, and any missing-source warnings.
- **Mac Prune Archived Semester Photos (`Vault::prune_semester_photos`):**
  - Validate that `semester.archived == true` (refusing to prune an active unarchived **Semester**).
  - Support `PruneSemesterScope::AllPhotos` (default) and `PruneSemesterScope::KeepReportSelections` (excluding `classroom_photos` rows present in `photo_report_selections`).
  - Within one transaction + post-commit file trash:
    1. Identify target `classroom_photos` rows in that **Semester** with `file_pruned = 0` (never matching `activity_id IS NULL` **Unassigned** photos).
    2. Set `file_pruned = 1` and bump `updated_at` on those rows (emitting HLC update ops so paired iPhones remove their local copies on next sync).
    3. Delete `face_references` rows whose `photo_id` is in the pruned set (never deleting `enrolment_relative_path IS NOT NULL` rows, `photo_tags`, `activity_rosters`, or `photo_report_selections`).
    4. Route each pruned local file (`classroom_photos/photos/<photo_id>/<filename>`) to **reversible macOS Trash** via `TrashAdapter` (removing its empty `<photo_id>/` parent folder).
    5. Purge the pruned `photo_id`s from the local `FaceCache`.
  - Return pruned count, bytes reclaimed, removed photo-backed `face_references` count, and any warnings.
- **iPhone Archive-Aware Sync & Safe Local Offload (`crates/cubby-ffi`):**
  - **Bootstrap & Incremental Sync (`PeerSyncClient`):**
    - After `install_bootstrap_snapshot`, filter `manifest.blobs` through `BlobRetentionPolicy { exclude_archived_semesters: true }` against the installed `vault.db` before downloading.
    - During incremental sync, pass `BlobRetentionPolicy { exclude_archived_semesters: true }` to `missing_blob_entries_with_policy` (unless the user explicitly disabled *"Auto-offload archived semesters"* and requested downloading archived photos, in which case `exclude_archived_semesters: false` still respects `file_pruned = 1`).
    - When `apply_remote_ops` applies remote `file_pruned = 1` rows, unlink the corresponding local photo files immediately and purge them in post-sync `reconcile_face_cache`.
  - **Unsynced / Unpaired Safety Guard (`Vault::check_mobile_offload_eligibility`):**
    - Refuse local offloading unless:
      1. At least one `sync_peers` row exists (iPhone is paired with MacBook), **AND**
      2. There are zero unpushed `sync_outbox` ops (`MAX(seq) <= peer.last_pushed_seq`) and zero unuploaded local photos (ensuring MacBook already holds every local capture).
    - When eligible, `offload_archived_semester_photos(semester_id: Option<String>)` unlinks local `classroom_photos/photos/...` files for archived **Semesters** without modifying `vault.db` or emitting any sync ops, returning count and bytes reclaimed.
    - At the end of a successful `PeerSyncClient` incremental sync (only after push + pull + blob upload succeed with zero errors), when the iPhone-local `auto_offload_archived_semesters` flag is enabled (default `true`), automatically invoke `offload_archived_semester_photos(None)`.
  - **CoreML Gallery Hydration Resilience (Phase 3 Contract Extension):**
    - When `FaceInferencePort` / `CubbyFaceCoreML` loads a consented student's **Reference Gallery** on iPhone, skip any `photo_id`-backed reference whose local file is currently offloaded (neither failing nor stalling analysis), while continuing to use all local `enrolments/` portraits, cached `FaceCache` embeddings, and active-semester photo references.
- **Clear Local Face Cache (Mac & iPhone):**
  - Expose `clear_local_face_cache` purging `cached_photo_faces`, `cached_enrolment_embeddings`, `cached_photo_state`, and `local_face_jobs` and running `VACUUM` on the device-local `FaceCache` SQLite file outside the **Vault** (reclaiming disk space immediately with zero effect on `vault.db`, `face_consent`, or **Reference Galleries**).
- **Photo Availability State on Read Models (Mac & iPhone):**
  - Expose an explicit enum `PhotoFileState = Available | Offloaded | Pruned` on Classroom Photo read models (`Pruned` when `file_pruned == 1`, `Offloaded` when `file_pruned == 0` and local file is absent on disk, `Available` when local file exists), so desktop and iOS UIs render crisp placeholders without guessing from broken image URLs.

### 4. Desktop Svelte 5 UI (`src/`) & iPhone SwiftUI UI (`ios/`)

- **Desktop (`src/`):**
  - **Legacy Importer Wizard (`LegacyImportModal.svelte`):**
    - Reachable from **Settings** (Vault / Classroom section), `Classroom → Students → Manage Class ⋯`, and a subtle secondary button on the empty first-run **Classroom** setup card when a Vault has 0 Classes.
    - 3 calm steps:
      1. **Select Sources:** Checkboxes & native file/folder pickers for **FieldNotes** (`fieldnotes.db`, auto-detecting `~/Library/Application Support/FieldNotes/fieldnotes.db` if present) and **Photo Coverage** (`PhotoVault` folder, auto-detecting `~/Documents/PhotoVault` if present), plus Target **Class** selector (create from FieldNotes / create new / existing Class).
      2. **Review & Match (Dry-Run):** Live summary cards (`New` vs `Already imported (skipped)` counts, estimated media size, missing-file warnings), editable **Student Match Review** table (showing FieldNotes + Photo Coverage + Existing Cubby pairing per row), explicit **Face Matching Consent** checkbox (default ON when legacy opted-in students exist, noting raw ONNX vectors are never imported and any >20 overflow is trimmed to 20), and optional `PhotoVault/inbox/` toggle if images are present.
      3. **Import & Summary:** Progress indicator during blob copy/verification, final imported/skipped counts, any skipped-file warnings, and one-click **Open Classroom →**.
  - **Classroom Storage & Semester Archiving (`ClassroomStoragePanel.svelte` + `PruneSemesterModal.svelte`):**
    - Add `Archive` / `Unarchive` button directly on each **Semester** row in `Manage Class ⋯ → Semesters` (Phase 3's Semester tab) plus a subtle *"Manage Storage…"* link.
    - Add a **Classroom Storage** panel inside desktop **Settings** showing the full storage breakdown bar & per-**Semester** table (`Active` / `Archived`, photo count, on-disk size, pruned count), with **Archive / Unarchive**, **Export Semester Archive…**, **Export & Prune Photos…** (for archived semesters with unpruned photos), and **Clear Local Face Cache**.
    - **Export & Prune Modal:** Step 1 optional **Export Semester Archive to Folder…** (with *"Include Semester Reports"* checkbox default ON and *"Reveal in Finder"* after export, or *"Skip export — I already have a backup"*); Step 2 scope radio (**Prune all photos in this Semester** default vs **Keep Semester Report Selections** with exact MB preview for both), clear notice listing the count of photo-backed `face_references` to be removed while keeping enrolment portraits, tags, rosters, and reports intact, and **Move Photos to Trash** confirmation.
  - **Pruned Photo UX:** In `Photo Activities`, Lightbox, and `Reports → Semester Photo`, render `PhotoFileState::Pruned` tiles with a calm *"Archived externally"* badge + filename + confirmed **Photo Tags** + `★` indicator, disabling image-only actions (Export, Copy to Clipboard, Pick for Parents, Set as Cover, Face Analysis).
- **iPhone (`ios/`):**
  - **Settings → Classroom Storage (`ClassroomStorageView.swift`):**
    - Shows total on-iPhone **Vault** + **Classroom Storage** breakdown (per-**Semester** on-iPhone bytes, offloaded/pruned counts, Unassigned, Avatars/Covers/Enrolments, Assets/Inbox, and local **Face Cache**).
    - Device-local **"Auto-offload archived semesters"** toggle (`UserDefaults`, default `true`), explaining that archived photos remain safely on MacBook and re-download automatically if unarchived.
    - **"Offload Archived Semesters"** action (showing exact MB to reclaim; disabled with a clear explanation when unpaired or when unsynced local changes exist) plus per-archived-semester **Offload** button, and **"Clear Local Face Cache"** button.
    - Keep **Semester** archiving/unarchiving and Vault-wide **Prune** on MacBook.
  - **Offloaded / Pruned Photo UX:** In `Class → Photos` and Photo Detail, render `Offloaded` tiles with *"Archived on MacBook"* and `Pruned` tiles with *"Archived externally"* (preserving filename, **Photo Tags**, **Activity Roster** counts, cover photo, and `★ Report` badge while disabling Share, Pick for Parents, Set as Cover, and Face Analysis).

### 5. MCP Exclusion & Domain Documentation Deliverables

- **Strict MCP Exclusion:** Do **not** expose any legacy importer, semester archiving, Mac prune, iPhone offload, or face-cache clearing tools/resources/prompts in `crates/cubby-core/src/mcp/` (neither desktop stdio nor `McpMode::EmbeddedMobile`).
- **Glossary (`GLOSSARY.md`):** Add under **Classroom**:
  - **Offloaded Photo**: A **Classroom Photo** from an archived **Semester** whose local image file has been removed from a **Paired Device** (or skipped during sync) to save space while the original remains in the MacBook **Vault** and can be re-downloaded over LAN. *(Avoid: evicted blob, ghost photo)*
  - **Pruned Photo**: A **Classroom Photo** from an archived **Semester** whose raw image file has been intentionally removed from the MacBook **Vault** (typically after exporting an external archive) while preserving its metadata, **Activity Roster** counts, **Photo Tags**, and **Photo Report Selections** across devices. *(Avoid: deleted photo, purged record)*
- **ADR (`docs/adr/0020-classroom-photo-offloading-and-pruning.md`):** Record why **Cubby** splits multi-year photo storage reclamation into device-local **Offloaded Photos** (filtered on mobile via `semesters.archived = 1` without bumping `SYNC_PROTOCOL_VERSION`) and Vault-wide synced **Pruned Photos** (`classroom_photos.file_pruned = 1`, routed to macOS Trash and excluded from blob manifests globally), preserving `ADR-0015` sync integrity and `ADR-0019` biometric boundaries.

---

## Testing Decisions

Every layer must be verified through real Rust-backed seams — never emulating **Vault**, sync, or SQLite behavior in TypeScript or Swift fakes ([ADR-0004](../../docs/adr/0004-specta-ipc-contract-and-rust-backed-tests.md), [ADR-0016](../../docs/adr/0016-native-swiftui-ios-companion-and-embedded-mcp.md)).

1. **`cubby-core` (Rust — `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer cargo test`):**
   - **Migration `0011` & Sync Integrity (`vault::sync::`):**
     - Verify fresh Vault init and v10 → v11 upgrade preserving existing Classroom Hub rows (`file_pruned` defaults to `0` with zero outbox churn).
     - Verify `TABLE_SCHEMAS`, `classroom_photos` triggers, and `TableExercise` pass all sync contract checks.
     - Verify two-Vault sync: Mac prunes an archived semester (`file_pruned = 1`), syncs to Peer, Peer removes local photo file and purges `FaceCache` row, `missing_blob_entries` returns empty on both Vaults, and `BootstrapSnapshot` omits pruned photos.
     - Verify `BlobRetentionPolicy { exclude_archived_semesters: true }`: omits archived-semester photos while always retaining `Unassigned` photos, `avatars/`, `covers/`, `enrolments/`, `assets/`, and `inbox/`, and includes non-pruned photos again once `semesters.archived` flips back to `0`.
   - **Legacy Migration Importer (fixture SQLite DBs in real WAL mode):**
     - Build synthetic real-SQLite fixtures matching exact standalone FieldNotes (including `reports.month`, orphan `collation_groups` & `collation_observation_overrides` without a `reports` row, resolved vs unresolved `inbox_items`, `nickname`, `is_quote`, `is_milestone`, multi-student & whole-class observations) and standalone Photo Coverage (including active `-wal` uncheckpointed rows, `.jpg`/`.HEIC` avatars, 21+ `face_references` overflow, `faces.embedding` BLOBs, `face_rejections`, `faces.dismissed = 1`, `report_selections`, `report_done`, missing source file, and optional `inbox/` images).
     - Assert byte-for-byte hash equality (and unchanged mtime) on the original fixture `.db`/`-wal`/`-shm` files after preview and commit (proving zero mutation/checkpointing).
     - Assert dual-source unified merge into one **Class** with zero duplicate **Students**, complete FieldNotes + Photo Coverage row preservation, zero raw embeddings anywhere in `vault.db`, exact `GALLERY_CAP = 20` prioritization (enrolments first), `preserve_face_consent = false` demotion to *was a face tag*, rollback + copied-file cleanup on injected failure, and idempotent re-run skipping existing records without overwriting post-import edits.
   - **Storage Accounting, Mac Export & Prune, and Mobile Offload Safety:**
     - Test `classroom_storage_summary` byte/count accuracy across active, archived, offloaded, pruned, unassigned, avatars, covers, enrolments, and `FaceCache`.
     - Test `export_semester_archive` (folder layout, collision suffixes, optional `Semester Reports/`, missing-source warnings).
     - Test `prune_semester_photos` refusing active semesters, testing both `AllPhotos` and `KeepReportSelections`, verifying `FakeTrashAdapter` receives pruned files (never `enrolments/`), verifying photo-backed `face_references` cleanup while preserving enrolment portraits, tags, rosters, and report selections, and verifying `FaceCache` purge + `clear_local_face_cache` compaction.
     - Test mobile offload safety guard refusing when unpaired (`sync_peers` empty) or when unpushed outbox ops exist, succeeding after sync, leaving `vault.db` and `sync_outbox` untouched, and verifying `copy_reports` gracefully warns on pruned report photos.
   - **MCP Negative Test:** Assert zero legacy-import, archive, prune, or offload tools exist in `LocalDesktop` or `EmbeddedMobile` tool catalogs.
2. **End-to-End Wire Seam (`cubby-ffi` `peer_sync_client_loopback`):**
   - Extend loopback pinned-TLS sync tests to verify:
     - Fresh mobile bootstrap skips `semesters.archived = 1` and `file_pruned = 1` photos while downloading active photos, avatars, covers, and enrolments.
     - Post-sync auto-offload removes local archived-semester photos only after push succeeds, and never re-downloads them on subsequent syncs.
     - Unarchiving a **Semester** on Mac causes the next iPhone sync to re-download non-pruned photos cleanly.
     - Syncing a Mac `file_pruned = 1` update removes the local copy on iPhone automatically.
3. **Desktop Svelte 5 (`npm run check` + `npm test`):**
   - Real `StdioVaultClient` integration tests covering the 3-step Legacy Import Wizard (dry-run Student Match Review, consent toggle, re-run skipped counts), `Manage Class ⋯ → Semesters` Archive/Unarchive, `Settings → Classroom Storage` breakdown + Export & Prune modal (`All` vs `Keep Report Selections`) + Clear Face Cache, and `Archived externally` placeholder tiles.
4. **iOS Companion (`scripts/verify-ios.sh --rebuild-xcframework --ios-sim`):**
   - Swift Testing (`@Test`, parallel suites, per-test temp dirs, real `CubbyCore.xcframework`):
     - `ClassroomStorageView` / store loading real breakdown metrics, unpaired/unsynced offload refusal, safe manual offload after mock-synced peer state, `autoOffloadArchivedSemesters` default-on preference, and Clear Local Face Cache.
     - `PhotoFileState` (`available` / `offloaded` / `pruned`) rendering & disabled image-action state in `ClassPhotosStore`, plus CoreML gallery loader gracefully skipping offloaded `photo_id` refs without stalling analysis.

---

## Out of Scope

- Automatically deleting, archiving, or modifying the standalone legacy `fieldnotes.db` or `PhotoVault/` folders after import (users decide when to retire or archive their old apps).
- Re-attaching/restoring already-pruned photos (`file_pruned = 1`) from external archive folders back into the Mac **Vault**.
- Downscaling/transcoding archived photos into low-resolution proxies in place of full offload/prune.
- Exposing legacy migration, semester archiving, photo pruning, or storage offloading to MCP (`LocalDesktop` or `EmbeddedMobile`).
- Archiving or unarchiving **Semesters** or running Vault-wide **Prune** from iPhone (administrative actions stay on MacBook).

---

## Further Notes

- Live legacy databases verified read-only prior to specification:
  - Standalone **FieldNotes** (`~/Library/Application Support/FieldNotes/fieldnotes.db`): 1 class (`PN1`, `2026-27`), 15 students, 6 domain tags matching Cubby's starter **Learning Domains**, 10 observations, full support for `reports`, `collation_groups`, `collation_group_observations`, and `collation_observation_overrides`.
  - Standalone **Photo Coverage** (`~/Documents/PhotoVault`): 1 semester (`Fall 2026`), 3 categories (`English`, `IB`, `Art`), 15 matching students (`face_consent = 1`, `.jpg`/`.HEIC` avatars), 8 activities, 286 photos (~576 MB photos, ~4.9 MB avatars, ~4.9 MB enrolments, 4.1 MB uncheckpointed `-wal`), 365 tags, 234 face references (15 enrolments + 219 photo-backed, including 1 student with 21 refs exceeding `GALLERY_CAP = 20`), 61 rejections, 50 report selections, 5 `Done` sign-offs.
- Foundational specs: [Phase 1](../unified-classroom-hub-phase-1/spec.md), [Phase 2](../unified-classroom-hub-phase-2/spec.md), and [Phase 3](../unified-classroom-hub-phase-3/spec.md).
- Key references: [adding-persisted-entities.md](../../docs/agents/adding-persisted-entities.md), [ADR-0004](../../docs/adr/0004-specta-ipc-contract-and-rust-backed-tests.md), [ADR-0015](../../docs/adr/0015-zero-cloud-hlc-peer-sync.md), [ADR-0016](../../docs/adr/0016-native-swiftui-ios-companion-and-embedded-mcp.md), and [ADR-0019](../../docs/adr/0019-classroom-hub-biometric-separation-and-coreml.md).
