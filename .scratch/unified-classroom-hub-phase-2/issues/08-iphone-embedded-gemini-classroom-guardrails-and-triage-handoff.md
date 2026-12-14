# 08: iPhone Embedded Gemini Classroom Guardrails & Unsorted Triage Handoff

**What to build:** Connect Phase 2's Classroom MCP tools (`05`) into the iPhone's embedded **Gemini** host with human-readable activity pills, fail-closed native confirmation cards for destructive Classroom actions and `teacher_edited` report overwrites, a 1-tap **✨ Triage with Gemini** handoff from `Class → Notes`, and automatic `ClassStore` refresh after Gemini vault mutations.

**Blocked by:** 05: Classroom MCP Tools, Prompts & `McpMode::EmbeddedMobile` Guardrails; 07: iPhone `Class` (`Notes` & `Roster`) via `cubby-ffi` UniFFI

**Status:** resolved

- [ ] **Updated `CubbyCore.xcframework` & Classroom tool catalog:** Rebuild `CubbyCore.xcframework` so `CubbyClient` exposes all Phase 2 `McpMode::EmbeddedMobile` Classroom tools and updated system instructions to `GeminiMCPHost`, with concise human-readable activity pill labels for every Classroom tool (e.g., *Checked Coverage Radar*, *Created Observation*, *Triaged Unsorted Note*, *Saved Report Draft*).
- [ ] **Fail-closed native confirmation cards:**
  - Pause on a native confirmation card before executing `delete_observation` or `dismiss_unsorted_note`, displaying human-readable details (affected student name / note excerpt) fetched from the local **Vault**.
  - Pause on a native confirmation card before executing `save_monthly_report_draft` whenever `overwrite_teacher_edited == true`, clearly warning the teacher that their manually edited **Monthly Report** draft will be replaced.
  - Auto-execute non-destructive Classroom reads, `create_observation`, `capture_unsorted_note`, `triage_unsorted_note`, `upsert_collation_group`, and non-overwriting `save_monthly_report_draft` calls with live activity pills.
- [ ] **Contextual `✨ Triage with Gemini` handoff:** Add a **✨ Triage with Gemini** action inside `Class → Notes`'s **Unsorted Notes** queue sheet that opens the **`Gemini`** tab with a pre-attached Classroom triage prompt/context for the waiting **Unsorted Notes** (never leaving the teacher to copy/paste raw notes manually).
- [ ] **Live UI refresh after Gemini mutations:** Trigger `ClassStore` refresh whenever Gemini executes a mutating Classroom MCP tool so triaged **Unsorted Notes**, newly logged **Observations**, updated **Coverage Radar** counts, and drafted **Monthly Reports** reflect immediately in the **`Class`** tab.
- [x] **Verification:** Run `scripts/verify-ios.sh --rebuild-xcframework --ios-sim` with Swift Testing suites verifying `GeminiMCPHost.evaluateSafety`, confirmation card metadata for `delete_observation`, `dismiss_unsorted_note`, and `save_monthly_report_draft(overwrite_teacher_edited: true)`, auto-execution of constructive Classroom tools, and `ClassStore` refresh after mutations.

## Comments

- Resolved on `feat/unified-classroom-hub-phase-2` (merged at `3e94bfa`; post-review hardening at `1774ed3`).
