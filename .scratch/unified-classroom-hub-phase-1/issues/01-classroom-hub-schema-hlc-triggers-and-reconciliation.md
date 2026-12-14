# 01: Classroom Hub Schema (0010), HLC Sync Triggers & Reconciliation

**What to build:** Add the additive Classroom Hub schema migration (version 10) for all 24 synced **Vault** tables—covering **Classes**, **Students**, **Semesters**, **Learning Domains**, **Report Sections**, **Observations**, **Unsorted Notes**, **Monthly Reports**, **Collation Groups**, **Photo Activities**, **Activity Rosters**, **Classroom Photos**, **Photo Tags**, **Reference Gallery** pointers, box-keyed face rejections/dismissals, and **Photo Report Selections**—fully wired into **Cubby**'s Hybrid Logical Clock (HLC) trigger and sync reconciliation engine (`ADR-0015`, `ADR-0019`). Pre-seed the six starter **Learning Domains** (*Self-Help*, *Social*, *Inquiry*, *Language*, *Motor*, *Numeracy*) with deterministic UUIDs before triggers fire so upgrading an existing **Vault** emits zero outbox churn to older paired devices.

**Blocked by:** None (can start immediately)

**Status:** resolved

- [ ] Migration `0010` creates all 24 UUID-keyed Classroom Hub tables with `ON DELETE CASCADE` / `ON DELETE SET NULL` foreign keys, required `CHECK` constraints (including fixed inline `english` / `ib` / `art` **Photo Activity** categories, `Photo Tag` provenance values, `Unsorted Note` sources, `Monthly Report` statuses, `Collation Group` types, and mutually exclusive `photo_id` vs enrolment image on `face_references`), and supporting indexes while preserving released migrations `1–9`.
- [ ] Six starter **Learning Domains** seed with deterministic UUIDs prior to trigger installation so fresh and upgraded **Vaults** share identical IDs without generating spurious `sync_outbox` ops.
- [ ] Every new table has matching `AFTER INSERT`, `AFTER UPDATE`, and `AFTER DELETE` HLC triggers honoring `sync_control.suppress_triggers`, monotonic clock advancement, canonical alphabetized `pk_json`, full `row_json`, `sync_row_clock`, and `sync_outbox`.
- [ ] All 24 tables are registered in matching parent-before-child topological order in `SYNC_DOMAIN_TABLES` and `TABLE_SCHEMAS`, with `note_columns` enabled for conflict-preserving Markdown merges on `observations.raw_text`, `unsorted_notes.raw_text`, `monthly_reports.draft_text`, and `collation_groups.summary_text`.
- [ ] Offline duplicate **Learning Domain** names created on separate devices canonicalize deterministically on sync, remapping `observation_domains` and `report_section_domains` links and emitting converged ops cleanly.
- [x] `TableExercise` sync schema/trigger compliance checks pass for all 24 tables, fresh and v9 → v10 upgraded **Vaults** preserve existing data across reopen, and two-Vault reconciler tests verify concurrent edits, Markdown conflict merges, domain canonicalization, and cascade/set-null deletes with zero foreign-key violations.

## Comments

- Resolved on `feat/unified-classroom-hub-phase-1` (merged at `e1cd2c0`; post-review hardening at `b2061f3`). Implemented all 25 tables / 75 HLC triggers from `spec.md` with pre-trigger deterministic starter `learning_domains` UUIDs and two-Vault reconciliation tests.
