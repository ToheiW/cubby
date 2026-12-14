# 05: Classroom MCP Tools, Prompts & `McpMode::EmbeddedMobile` Guardrails

**What to build:** Extend **Cubby**'s Rust MCP server with the complete FieldNotes Classroom surface—shared across desktop stdio MCP (Claude/Cursor) and iPhone's in-process `McpMode::EmbeddedMobile`—including a lightweight `classroom` summary in `get_vault_overview`, roster/radar/observation/unsorted/report tools, `triage-unsorted-notes` and `draft-monthly-report` prompts, strict biometric/deletion exclusions, `teacher_edited` overwrite protection, and mobile confirmation guardrails.

**Blocked by:** None (can start immediately once Phase 1 is merged)

**Status:** resolved

- [ ] **Overview summary & read-only resource:** Extend `get_vault_overview` and `vault://overview` with a lightweight `classroom` summary (active **Class** ID/name, active **Student** count, under-target count, waiting **Unsorted Notes** count, open/draft **Monthly Reports** count), and expose `vault://classroom/roster` returning active **Students**, **Learning Domains**, and **Report Sections** while omitting all biometric/`face_consent` fields.
- [ ] **Read & constructive write Classroom tools:**
  - Read-only (`readOnlyHint: true`, `destructiveHint: false`): `get_classroom_roster`, `get_coverage_radar`, `list_observations`, `list_unsorted_notes`, `list_monthly_reports`, `get_monthly_report` (returning window, status, `draft_text`, `teacher_edited`, section-collated observations, **Collation Groups**, unfold overrides, and prior-report cited **Quote** IDs).
  - Constructive writes (`readOnlyHint: false`, `destructiveHint: false`): `create_observation` (accepting structured IDs or `@Student #domain` quick-capture text parsed via Phase 1's pure-Rust parser and returning structured ambiguity/unmatched errors rather than guessing), `update_observation`, `capture_unsorted_note` (`source: 'mcp'`), `triage_unsorted_note` (atomically creating 1..N **Observations** and removing the source **Unsorted Note**), `upsert_collation_group` (honoring durable teacher unfold overrides unless explicitly cleared), and `save_monthly_report_draft` (refusing to overwrite a `teacher_edited == true` report unless `overwrite_teacher_edited: true` is explicitly supplied).
- [ ] **Destructive tools, exclusions & `EmbeddedMobile` guardrails:**
  - Mark `delete_observation` and `dismiss_unsorted_note` with `destructiveHint: true` and register both in `MOBILE_CONFIRMATION_REQUIRED_TOOLS`.
  - Never expose deleting **Classes**, **Students**, **Learning Domains**, **Report Sections**, or **Monthly Reports**, and never expose `face_consent` or any biometric/photo-tag fields on MCP.
  - Update `LocalDesktop` and `EmbeddedMobile` system instructions to document Classroom tools and guardrails.
- [ ] **Workflow prompts:** Add `triage-unsorted-notes` (inspects roster/domains, splits notes without guessing ambiguous students, asks before dismissing raw notes) and `draft-monthly-report` (reads `get_monthly_report`, drafts under **Report Sections**, avoids already-used **Quotes**, respects `teacher_edited`).
- [x] **Verification:** Rust tests (`DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer cargo test`) exercise every tool, resource, and prompt in both `LocalDesktop` and `EmbeddedMobile` modes against real `Vault` instances, verifying ambiguity errors, `teacher_edited` overwrite refusal, confirmation flags, and forbidden-tool exclusions.

## Comments

- Resolved on `feat/unified-classroom-hub-phase-2` (merged at `59d0bce`; post-review hardening at `1774ed3`).
