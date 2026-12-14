# 05: Shared Roster, Semesters & FieldNotes Domain Operations

**What to build:** Implement transactional Rust **Vault** domain APIs for the shared roster (**Classes**, **Students**, **Semesters**) and the complete FieldNotes model (**Learning Domains**, **Report Sections**, **Observations**, **Unsorted Notes**, **Monthly Reports**, and **Collation Groups**), wired to the quick-capture parser and managed student avatar storage so Phase 2 desktop, iPhone, and MCP layers have a complete, sync-tested core.

**Blocked by:** 01: Classroom Hub Schema (0010), HLC Sync Triggers & Reconciliation; 02: Pure-Rust @Student / #domain Quick-Capture Parser; 04: BlobKind::ClassroomPhoto, Managed Media & Loopback Wire Sync

**Status:** resolved

- [ ] **Classes, Students & Semesters:** Full CRUD with class archiving and `coverage_radar_target`, student active/archived toggling, opt-in `face_consent`, aliases, managed avatar copy-and-replace under `classroom_photos/avatars/`, Rust-enforced per-class case-insensitive `short_name` uniqueness, and **Semester** CRUD with `archived` flag and domain validation refusing deletion while **Photo Activities** belong to that semester.
- [ ] **Learning Domains & Report Sections:** CRUD for **Vault**-level **Learning Domains** and per-**Class** ordered **Report Sections** with many-to-many **Learning Domain** mappings.
- [ ] **Observations & Coverage Radar:** Create, update, list/filter, and delete **Observations** scoped to a **Class** with 0..N **Students** (supporting multi-student moments and whole-class notes), 0..N **Learning Domains**, `is_quote`, `is_milestone`, `starred`, `context_text`, and `observed_at`; compute per-student Coverage Radar counts against the class target over any date window.
- [ ] **Unsorted Notes:** Capture raw unattributed notes (`quick_capture`, `manual_paste`, `mcp`), edit/list pending items, and transactionally triage an **Unsorted Note** into one or more **Observations** (or dismiss it), deleting the **Unsorted Note** in the same transaction.
- [ ] **Monthly Reports & Collation Groups:** Create/update/query **Monthly Reports** over explicit `(period_start, period_end)` windows (with helper to derive default `period_start` from the end of the previous report), track used **Observations** and prevent accidental **Quote** reuse queries, and manage **Collation Groups** (`progression` / `duplicate_cluster`), their member observations, and durable teacher un-fold overrides.
- [x] Verified through real `Vault` tests (invalid input, transactions, persistence across reopen) and two-Vault HLC sync convergence tests (including concurrent report/observation note merges and offline duplicate domain reconciliation).

## Comments

- Resolved on `feat/unified-classroom-hub-phase-1` (merged at `b3cc92f`; post-review in-tx delete reads, strict canonical `YYYY-MM-DD` validation, inverted report window guard, and triage fallback fixes at `b2061f3`).
