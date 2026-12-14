# Unified Classroom Hub — Phase 1: Data Model, Sync, Blob & Face-Cache Foundation

Status: resolved

## Problem Statement

A single teacher currently manages teaching materials in **Cubby**, daily student observations and monthly narrative reports in standalone FieldNotes, and classroom photo coverage with face-tagging suggestions in standalone Photo Coverage. Each app maintains its own separate student list, database, and file folder, and neither FieldNotes nor Photo Coverage shares **Cubby**'s zero-cloud MacBook ↔ iPhone peer-to-peer sync. Before desktop and iPhone UI screens, MCP tools, or CoreML face inference can be built into **Cubby**, the core **Vault** needs a unified, sync-safe, privacy-preserving data, blob, parser, and face-matching foundation that honours every proven workflow from both apps without leaking biometric data into synced databases or backups.

## Solution

Extend **Cubby**'s shared Rust core with a unified Classroom Hub foundation covering shared **Classes**, **Students**, and **Semesters** alongside complete FieldNotes and Photo Coverage domain models, all wired into **Cubby**'s existing Hybrid Logical Clock (HLC) peer-to-peer sync engine (`ADR-0015`) and content-addressed SHA-256 blob sync. Classroom photographs, student avatars, activity covers, and managed enrolment faces live under a dedicated `classroom_photos` media namespace completely isolated from curriculum **Assets** and the **Inbox**. Quick-capture `@Student`/`#domain` parsing and Photo Coverage's cosine **Reference Gallery** matching and geometry helpers live as pure, deterministic Rust modules, while raw 128-d face embedding vectors, per-photo detection state, and resumable analysis cursors stay exclusively inside a device-local SQLite face cache outside the **Vault** folder (`ADR-0019`).

## User Stories

### Shared Roster, Classes & Semesters

1. As a teacher, I want a single **Class** to own its **Students** and span multiple **Semesters** (and optionally loop up across school years), so that I never duplicate student records or lose observations and face enrolment when continuing with the same group.
2. As a teacher, I want to archive a **Class** when I move to a new group in a later year, so that past **Observations**, **Monthly Reports**, and **Photo Activities** remain intact without cluttering my current class.
3. As a teacher, I want to mark individual **Students** inactive/archived when a child leaves mid-year while adding new joiners, so that historical records stay accurate and active rosters stay current.
4. As a teacher, I want each **Student** to store a full/display name, a class-unique short name, optional aliases (nicknames, disambiguating initials, or secondary/CJK names), pronouns, avatar color, optional managed avatar photo, and an opt-in face-matching consent flag (off by default), so that one unified student record powers observations, reports, photo coverage, and optional face matching.
5. As a teacher, I want **Semesters** (two per school year, with optional start and end dates) to exist at the **Vault** level across **Classes**, so that reporting periods and photo organization don't have to be recreated per class.
6. As a teacher, I want each **Semester** to support an archived flag, so that future iPhone storage hygiene can skip retaining or downloading photos from finished semesters without another schema migration.
7. As a teacher, I want deleting a **Semester** that still holds **Photo Activities** to be refused by domain validation, so that I never accidentally orphan a semester's photo archive.
8. As a teacher, I want each **Class** to store its Coverage Radar observation target (defaulting to 3), so that under-observed **Students** stand out before report week on both Mac and iPhone.

### FieldNotes Observations, Unsorted Notes & Quick Capture

9. As a teacher, I want **Learning Domains** to exist at the **Vault** level with six pre-seeded starter domains (*Self-Help*, *Social*, *Inquiry*, *Language*, *Motor*, *Numeracy*) that I can add to or rename, so that developmental tags stay consistent across classes and school years.
10. As a teacher, I want **Observations** to belong to a **Class** and link to one or more **Students** (or zero **Students** for occasional whole-class notes) plus zero or more **Learning Domains**, so that group moments like *"Andy and Leo shared trains"* appear once in the Daily Log while counting toward every tagged child.
11. As a teacher, I want each **Observation** to preserve FieldNotes' **Quote** flag, **Milestone** flag, starred flag, optional context text, and timestamp, so that verbatim student quotes and developmental breakthroughs are tracked losslessly and ready for Phase 4 legacy import.
12. As a teacher, I want raw, unattributed captures to land in **Unsorted Notes** (distinct from the file-staging **Inbox**) and be transactionally deleted once triaged into one or more **Observations** or dismissed, so that my unsorted queue stays clean across devices.
13. As a teacher, I want a pure-Rust `@Student` / `#domain` quick-capture parser that resolves active **Students** case-insensitively with Unicode/CJK and multi-word longest-match support across short names, display names, and aliases, so that fast capture on Mac and iPhone behaves identically.
14. As a teacher, I want the quick-capture parser to resolve unambiguous first-name prefixes automatically, flag ambiguous matches as candidate lists rather than guessing, and surface unmatched `@` and `#` tokens explicitly, so that callers and UI never silently misattribute a note.
15. As a teacher, I want the quick-capture parser to produce a clean prose body (removing `#domain` tokens, stripping leading `@mention` prefixes with connectors, and stripping inline `@` sigils while keeping student names readable) alongside autocomplete trigger and completion helpers, so that captured notes read naturally in reports.

### Monthly Reports, Report Sections & Collation Groups

16. As a teacher, I want configurable **Report Sections** ordered per **Class** (such as *Overview*, *Social Skills*, *Motor Skills*, *Phonics* in Nursery vs *Reading & Writing* in Lower/Upper) mapped to **Learning Domains**, so that observations collate under the exact headings required for my class's level.
17. As a teacher, I want **Monthly Reports** to cover explicit `(period_start, period_end)` date windows (with an optional display label), so that irregular report due dates on the last working day of each month capture every observation since the previous report cutoff without fixed calendar-month gaps.
18. As a teacher, I want each **Monthly Report** to track status (`todo`, `draft`, `done`), Markdown narrative draft text, teacher-edited state, and the **Observations** used in it (including verbatim **Quotes**), so that I never accidentally reuse the same quote in a later report.
19. As a teacher, I want FieldNotes' per-student **Collation Groups** (**Progressions** with optional growth summaries and **Duplicate Clusters**) plus durable teacher un-fold overrides preserved in the schema, so that Phase 2 Report Studio and Phase 4 legacy import work losslessly.

### Photo Coverage, Managed Media & Semester Photo Reports

20. As a teacher, I want **Photo Activities** scoped to a **Class** and **Semester** with a name, date, optional description, optional managed cover photo, and an optional category from the fixed set *English*, *IB*, and *Art*, matching Photo Coverage's exact rules.
21. As a teacher, I want creating a **Photo Activity** to snapshot the **Class**'s active **Students** into its **Activity Roster** with manual `photo_count` starting at zero, and updating the roster to preserve existing counts for kept students, so that *Photographed* (`photo_count > 0`) and *Coverage* stay under my manual control.
22. As a teacher, I want an explicit *Sync count* operation on a **Photo Activity** that raises each roster row's `photo_count` up to its tagged photo count without ever lowering a count, while accepting manual or face tags never auto-bumps `photo_count`, preserving Photo Coverage's hand-controlled coverage promise.
23. As a teacher, I want **Classroom Photos** stored in a dedicated vault media namespace (with subfolders for activity/unassigned photos, student avatars, activity covers, and enrolment faces), completely separate from curriculum **Assets** and the **Inbox**, so that child photographs never mix with reusable teaching materials.
24. As a teacher, I want deleting a **Photo Activity** to be non-destructive—moving its **Classroom Photos** to **Unassigned** (`activity_id` cleared), dropping activity tags and **Photo Report Selections**, resetting affected **Done** sign-offs, and writing a dismissible report notice—rather than trashing the photo files.
25. As a teacher, I want moving a **Classroom Photo** between **Photo Activities** (or to **Unassigned**) to leave the file untouched on disk while preserving tags for students on the destination roster (demoting face-bound tags to *was a face tag*), dropping old **Photo Report Selections** with notice and **Done** reset, and clearing activity-scoped face state cleanly.
26. As a teacher, I want **Photo Report Selections** to enforce Photo Coverage's exact semester report rules: two **Report Activities** from two different categories (*English*, *IB*, *Art*), *Ready* when each holds two or three selected photos, automatic clearing of **Done** sign-off whenever a student's selections change, and refusal of category changes that would break a student's report.

### Biometric Privacy, Reference Gallery & Device-Local Face Cache

27. As a teacher, I want per-**Student** `face_consent` to be strictly opt-in (off by default) with no global master switch, so that no face matching runs until at least one student on a roster has consent enabled.
28. As a teacher, I want **Photo Tags** to record provenance (`manual`, `face chip`, `review queue`, `backfill`, `was a face tag`) alongside an optional normalized face box `(x, y, w, h)` in synced `vault.db`, while **Reference Gallery** pointers (referencing either an accepted **Classroom Photo** face box or a managed enrolment image) and box-keyed rejections/dismissals sync without any embedding vectors, so that Mac and iPhone share identical tagging and review outcomes without ever storing or transmitting biometrics in `vault.db`.
29. As a teacher, I want raw 128-d face embedding vectors, detected face boxes, per-photo analysis state (`face_state`, `unreadable_reason`, `analysed_model`), and resumable analysis job cursors stored strictly in a device-local SQLite face cache outside the **Vault** folder, so that backups, bootstrap snapshots, and LAN sync never carry biometric vectors.
30. As a teacher, I want Photo Coverage's exact pure-Rust cosine matching, gallery deduplication/capping (`FLOOR = 0.60`, `MARGIN = 0.30`, `GALLERY_CAP = 20`, `DUPLICATE_SIMILARITY = 0.97`, `IOU_MATCH = 0.5`), enrolment quality gates (`MIN_REF_WIDTH = 80.0`, `MIN_REF_SCORE = 0.80`, `MIN_REF_SHARPNESS = 40.0`), and 5-point alignment geometry ported verbatim into the core, so that suggestion chips, review queues, and backfill behave identically to Photo Coverage.
31. As a teacher, I want **Forget face data** (or disabling `face_consent`) to permanently unlink the child's managed enrolment face files (never sending them to OS Trash), delete their **Reference Gallery** rows, demote their face-bound **Photo Tags** to *was a face tag* without changing manual **Coverage** or reports, and purge their cached embeddings from the local face cache on both the initiating device and any peer that syncs the change.

### Peer-to-Peer Sync & Bootstrap

32. As a teacher, I want every Classroom Hub domain table registered in **Cubby**'s HLC sync triggers and reconciler so that offline edits on MacBook and iPhone converge cleanly over pinned-TLS LAN sync with zero orphan rows or foreign-key violations.
33. As a teacher, I want concurrent offline edits to observation notes, unsorted notes, monthly report narratives, and collation summaries to merge using **Cubby**'s conflict-preserving Markdown merge (`--- Sync Conflict (<Device>, <Date>) ---`), so that classroom notes and half-written reports are never silently overwritten.
34. As a teacher, I want offline duplicate **Learning Domain** names created on both MacBook and iPhone to canonicalize deterministically on sync (remapping observation and report-section links), and starter **Learning Domains** to seed with deterministic IDs before triggers fire, so that upgrading a **Vault** never emits noisy outbox ops to an older paired device.
35. As a teacher, I want all four managed classroom media types (`photos`, `avatars`, `covers`, `enrolments`) to sync via content-addressed SHA-256 blob manifests, bootstrap snapshots, and tamper-verified atomic installation over both the Mac sync server and the mobile sync client, with routine remote photo deletes routed to OS Trash and enrolment-face deletes permanently unlinked.

## Implementation Decisions

### Schema & Migration (`0010_classroom_hub`)

- Add an additive SQLite migration (`version 10`) using UUID `TEXT PRIMARY KEY` columns across all new synced tables, preserving released migrations `1–9`.
- **Core roster & period tables:**
  - `classes`: `id`, `name`, `academic_year`, `coverage_radar_target` (default `3`), `archived` (`0`/`1`), `created_at`, `updated_at`.
  - `students`: `id`, `class_id` (`REFERENCES classes(id) ON DELETE CASCADE`), `full_name`, `short_name`, `aliases_json` (JSON array of strings, default `'[]'`), `pronouns`, `avatar_color`, `avatar_relative_path`, `avatar_sha256`, `active` (`0`/`1`), `face_consent` (`0`/`1`, default `0`), `created_at`, `updated_at`. Enforce per-class case-insensitive `short_name` uniqueness in Rust domain validation (not a hard SQLite `UNIQUE` constraint) so remote sync never aborts on offline collisions.
  - `semesters`: `id`, `name`, `start_date`, `end_date`, `archived` (`0`/`1`, default `0`), `created_at`, `updated_at`.
- **FieldNotes tables:**
  - `learning_domains`: `id`, `name` (`UNIQUE COLLATE NOCASE`), `color_token`, `created_at`. Pre-seed the 6 starter domains (*Self-Help*, *Social*, *Inquiry*, *Language*, *Motor*, *Numeracy*) with deterministic UUIDs before creating sync triggers so upgrades emit zero outbox churn.
  - `class_report_sections`: `id`, `class_id` (`ON DELETE CASCADE`), `name`, `sort_order`, `created_at`, `updated_at`.
  - `report_section_domains`: `(section_id, domain_id)` composite PK, both `ON DELETE CASCADE`.
  - `observations`: `id`, `class_id` (`ON DELETE CASCADE`), `raw_text`, `is_quote` (`0`/`1`), `is_milestone` (`0`/`1`), `starred` (`0`/`1`), `context_text`, `observed_at`, `created_at`, `updated_at`.
  - `observation_students`: `(observation_id, student_id)` composite PK, both `ON DELETE CASCADE`.
  - `observation_domains`: `(observation_id, domain_id)` composite PK, both `ON DELETE CASCADE`.
  - `unsorted_notes`: `id`, `class_id` (`ON DELETE CASCADE`), `raw_text`, `source` (`CHECK IN ('quick_capture', 'manual_paste', 'mcp')`), `captured_at`, `created_at`, `updated_at`. Deleted transactionally when triaged or dismissed.
  - `monthly_reports`: `id`, `class_id` (`ON DELETE CASCADE`), `student_id` (`ON DELETE CASCADE`), `period_start`, `period_end`, `period_label`, `status` (`CHECK IN ('todo', 'draft', 'done')`), `draft_text`, `teacher_edited` (`0`/`1`), `created_at`, `updated_at`.
  - `report_observations`: `(report_id, observation_id)` composite PK, both `ON DELETE CASCADE`.
  - `collation_groups`: `id`, `monthly_report_id` (`ON DELETE CASCADE`), `student_id` (`ON DELETE CASCADE`), `group_type` (`CHECK IN ('progression', 'duplicate_cluster')`), `summary_text`, `teacher_edited` (`0`/`1`), `created_at`, `updated_at`.
  - `collation_group_observations`: `(group_id, observation_id)` composite PK, both `ON DELETE CASCADE`.
  - `collation_observation_overrides`: `(monthly_report_id, observation_id)` composite PK, both `ON DELETE CASCADE`.
- **Photo Coverage tables:**
  - `photo_activities`: `id`, `class_id` (`ON DELETE CASCADE`), `semester_id` (`ON DELETE CASCADE`), `name`, `description`, `cover_relative_path`, `cover_sha256`, `activity_date`, `category` (`NULL` or `CHECK IN ('english', 'ib', 'art')`), `created_at`, `updated_at`. Refuse deleting a **Semester** while it still has **Photo Activities** in Rust domain validation (keeping SQLite FKs as `CASCADE`/`SET NULL` per Cubby's sync engine contract).
  - `activity_rosters`: `(activity_id, student_id)` composite PK (`ON DELETE CASCADE`), `photo_count` (default `0`, `CHECK >= 0`).
  - `classroom_photos`: `id`, `activity_id` (`REFERENCES photo_activities(id) ON DELETE SET NULL`), `relative_path`, `content_sha256`, `size_bytes`, `original_filename`, `captured_at`, `created_at`, `updated_at`.
  - `photo_tags`: `(photo_id, student_id)` composite PK (`ON DELETE CASCADE`), `source` (`CHECK IN ('manual', 'face chip', 'review queue', 'backfill', 'was a face tag')`), nullable normalized face box (`face_box_x`, `face_box_y`, `face_box_w`, `face_box_h`), `created_at`, `updated_at`.
  - `face_references`: `id`, `student_id` (`ON DELETE CASCADE`), `photo_id` (`REFERENCES classroom_photos(id) ON DELETE CASCADE`, nullable), `enrolment_relative_path` (nullable), `enrolment_sha256` (nullable), `enrolment_size_bytes` (nullable), `box_x`, `box_y`, `box_w`, `box_h`, `added_at`, with a `CHECK` enforcing that each row points to either a `photo_id` or an enrolment image (never both or neither).
  - `face_rejections`: `id`, `photo_id` (`ON DELETE CASCADE`), `student_id` (`ON DELETE CASCADE`), `box_x`, `box_y`, `box_w`, `box_h`, `created_at`.
  - `face_dismissals`: `id`, `photo_id` (`ON DELETE CASCADE`), `box_x`, `box_y`, `box_w`, `box_h`, `created_at`.
  - `photo_report_selections`: `(student_id, photo_id)` composite PK (`ON DELETE CASCADE`), `created_at`.
  - `photo_report_done`: `(student_id, semester_id)` composite PK (`ON DELETE CASCADE`), `signed_off_at`.
  - `photo_report_notices`: `id`, `message`, `created_at`.

### HLC Sync Engine & Conflict Resolution

- Register every new table in topological parent-before-child order in `SYNC_DOMAIN_TABLES` and `TABLE_SCHEMAS`, with matching `AFTER INSERT`, `AFTER UPDATE`, and `AFTER DELETE` triggers following `0009_peer_sync` (`suppress_triggers`, monotonic HLC advance, canonical alphabetized `pk_json`, full `row_json`, `sync_row_clock`, `sync_outbox`).
- Enable conflict-preserving Markdown/text merging (`note_columns`) on `observations.raw_text`, `unsorted_notes.raw_text`, `monthly_reports.draft_text`, and `collation_groups.summary_text`.
- Add deterministic offline UNIQUE-name canonicalization for `learning_domains.name` (matching `tags` and `print_profiles` in the conflict resolver), remapping `observation_domains` and `report_section_domains` FKs and emitting converged ops.
- Apply standard HLC last-write-wins for scalar columns (`activity_rosters.photo_count`, `students.face_consent`, `monthly_reports.status`, `photo_tags.source`, etc.).
- Keep `SYNC_PROTOCOL_VERSION` at `1` during Phase 1; because starter `learning_domains` seed prior to trigger creation and no UI writes Classroom Hub rows yet, existing paired iPhone builds continue syncing without disruption.

### Managed Classroom Media & `BlobKind::ClassroomPhoto`

- Add a dedicated `classroom_photos` top-level directory inside the **Vault** with four namespaced subfolders:
  - `classroom_photos/photos/<photo_id>/<filename>`
  - `classroom_photos/avatars/<student_id>/<token>/<filename>`
  - `classroom_photos/covers/<activity_id>/<token>/<filename>`
  - `classroom_photos/enrolments/<face_ref_id>/<filename>`
- Extend `BlobKind` with `ClassroomPhoto` across the core blob manifest, bootstrap snapshot builder, path validator (rejecting traversal/symlinks), local SHA-256 lookup, atomic tamper-verified installer, Mac sync server routes, and mobile peer sync client.
- Route routine local and remote-synced deletes of `classroom_photos/photos/...`, `avatars/...`, and `covers/...` through `TrashAdapter` (reversible macOS Trash). Permanently unlink `classroom_photos/enrolments/...` files (never OS Trash) when removing an enrolment reference or running **Forget face data**, both locally and when applying a remote delete of `face_references`.

### Core Domain Modules, Quick-Capture Parser & Face Matching

- Organize Classroom Hub domain logic in `cubby-core` behind clean, transactionally atomic domain modules covering:
  - **Roster & Semesters:** Class/Student/Semester CRUD, archive/unarchive, class-unique `short_name` validation, Semester delete guard when activities exist, and managed avatar copy-and-verify.
  - **FieldNotes:** Learning Domain CRUD, Report Section CRUD & domain mappings, Observation CRUD (0..N students, 0..N domains, Quote/Milestone/starred/context), Coverage Radar counts, Unsorted Note capture & transactional triage/dismissal, Monthly Report CRUD & window lookup, used-observation/quote tracking, and Collation Group + override operations.
  - **Quick-Capture Parser:** Pure function porting FieldNotes' leading-mention stripping, connector handling, mid-sentence `@mention` replacement, `#domain` extraction, and inline autocomplete trigger/completion helpers, extended with Unicode/CJK support, multi-word longest-match across `short_name`/`full_name`/`aliases`, and explicit reporting of ambiguous candidate matches and unmatched tokens.
  - **Photo Coverage:** Photo Activity CRUD (with automatic active-student roster snapshotting, non-destructive delete to **Unassigned**, and category-change report guard), Activity Roster updates & upward-only *Sync count*, Classroom Photo import/move/unassign/delete, Photo Tag CRUD (manual, face chip, review queue, backfill, demotion to *was a face tag*), Semester Photo Report selection/readiness/done/notice invariants, Reference Gallery management, box-keyed rejections/dismissals, and **Forget face data**.
  - **Face Gallery Matcher & Geometry:** Pure-Rust port of Photo Coverage's constants (`FLOOR = 0.60`, `MARGIN = 0.30`, `GALLERY_CAP = 20`, `DUPLICATE_SIMILARITY = 0.97`, `IOU_MATCH = 0.5`, `MIN_REF_WIDTH = 80.0`, `MIN_REF_SCORE = 0.80`, `MIN_REF_SHARPNESS = 40.0`, 5-point `TEMPLATE`), cosine similarity scoring, clear-match vs top-3 review-queue classification (filtering tagged students, rejected pairs, and dismissed boxes by IoU ≥ 0.5), gallery near-duplicate suppression and cap enforcement, IoU box re-attachment, and enrolment quality gating.

### Device-Local SQLite Face Cache (`ADR-0019`)

- Build a standalone `FaceCache` SQLite store opened at a caller-provided path outside the **Vault** folder (keyed by `vault_id`), storing:
  - `cached_photo_faces`: detected face boxes, scores, sharpness, frontal flag, `model_id`, `content_sha256`, and 128-d `f32` embedding `BLOB`s (retained only for faces matching an opted-in child above `FLOOR` or backing an accepted **Reference Gallery** entry).
  - `cached_enrolment_embeddings`: `face_reference_id`, `content_sha256`, `model_id`, and 128-d `f32` embedding `BLOB`.
  - `cached_photo_state`: per-photo `content_sha256`, `face_state`, `unreadable_reason`, and `analysed_model`.
  - `local_face_jobs`: per-activity resumable `status`, `cursor_photo_id`, `message`, and `updated_at` (with progress derived from cursor + photo count, matching Photo Coverage `ADR-0006`).
- Provide explicit invalidation and privacy cleanup operations: model-version rebuild reset, activity analysis reset when a student opts in or adds a non-duplicate reference, and complete per-student embedding purge invoked whenever **Forget face data** or `face_consent = 0` occurs locally or arrives via remote sync.

## Testing Decisions

Good tests verify observable **Vault**, sync, media, and cache outcomes through public APIs using real SQLite databases, real filesystems, and real localhost TLS — never asserting private SQL details or emulating **Vault** behavior in fakes.

1. **Primary seam — `Vault` + Two-Vault Sync Reconciler (`cubby-core` with `FakeTrashAdapter`):**
   - Test both fresh **Vault** initialization and v9 → v10 upgrade with existing Lessons/Assets/Timetable/Calendar data intact across reopen.
   - Test all Classroom Hub domain CRUD and invariants: looping classes/students, Semester delete guard, multi-student & whole-class observations, transactional Unsorted Note triage, custom report windows & Report Sections, Collation Groups, Photo Coverage `Ready`/`Done`/manual `photo_count`/*Sync count*/non-destructive activity delete/photo moves, and **Forget face data** (verifying tags demote to *was a face tag*, coverage is untouched, and enrolment files are permanently unlinked rather than routed to `FakeTrashAdapter`).
   - Follow existing sync prior art (`sync::tests` `TableExercise` and `sync::reconciler_tests`): verify every new table's columns, PK JSON, FKs, and triggers match `TABLE_SCHEMAS`, then exercise two real `Vault`s syncing concurrent edits, Markdown note merges, `learning_domains` duplicate-name canonicalization, cascading/set-null deletes, `BlobKind::ClassroomPhoto` manifest/install/tamper rejection, and `VACUUM INTO` bootstrap snapshots.
   - Verify `FaceCache` in a separate temporary directory outside the **Vault**: confirm zero embeddings exist in `vault.db` or bootstrap snapshots, model-version changes invalidate cached embeddings, and both local and remotely synced `face_consent = 0` / **Forget face data** purge the child's cached vectors.
2. **End-to-end wire seam — Mac `sync_server` ↔ `cubby-ffi` `PeerSyncClient`:**
   - Extend the existing `peer_sync_client_loopback` pinned-TLS localhost integration suite to verify Classroom Hub domain ops and `<vault>/classroom_photos/` blobs round-trip cleanly across both first-time bootstrap and incremental sync.
3. **Pure logic seam (`cubby-core`):**
   - Direct input/output unit tests for the `@Student`/`#domain` parser (Unicode/CJK, multi-word aliases, leading vs inline mentions, ambiguous candidates, unmatched tokens, autocomplete helpers) and face-gallery cosine matcher + geometry (`FLOOR = 0.60`, `MARGIN = 0.30`, `GALLERY_CAP = 20`, `DUPLICATE_SIMILARITY = 0.97`, `IOU_MATCH = 0.5`, enrolment quality gates, rejection/dismissal filtering).

## Out of Scope

- Desktop Tauri IPC protocol ops (`session/protocol.rs`), regenerated TypeScript bindings, and Svelte 5 desktop UI views (Phase 2 & Phase 3).
- `cubby-ffi` domain UniFFI exports, Swift `CubbyClient` wrappers, `CubbyCore.xcframework` domain API, and iPhone SwiftUI screens (Phase 2 & Phase 3; Phase 1 touches `cubby-ffi` only for `BlobKind::ClassroomPhoto` sync client exhaustiveness).
- Desktop stdio and iOS embedded MCP tools for Classroom Hub (Phase 2).
- CoreML model conversion (`YuNet.mlpackage` / `SFace.mlpackage`), `FaceInferencePort`, and background inference workers (Phase 3).
- Legacy `fieldnotes.db` and Photo Coverage `vault.db` + `assets/` importer and iPhone semester photo storage pruning UI (Phase 4).

## Further Notes

- Canonical vocabulary is recorded in [GLOSSARY.md](../../GLOSSARY.md) under **Classroom**.
- Key architectural decisions: [ADR-0002](../../docs/adr/0002-self-contained-managed-vault.md) (self-contained Vault), [ADR-0015](../../docs/adr/0015-zero-cloud-hlc-peer-sync.md) (zero-cloud HLC peer sync), [ADR-0016](../../docs/adr/0016-native-swiftui-ios-companion-and-embedded-mcp.md) (shared `cubby-core` & native iOS companion), and [ADR-0019](../../docs/adr/0019-classroom-hub-biometric-separation-and-coreml.md) (biometric separation & CoreML standardization across macOS and iPhone).
- Implementation must satisfy every item in [adding-persisted-entities.md](../../docs/agents/adding-persisted-entities.md), verified with `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer cargo test`.
