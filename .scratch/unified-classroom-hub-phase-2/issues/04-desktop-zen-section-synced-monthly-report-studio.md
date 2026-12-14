# 04: Desktop Zen Section-Synced Monthly Report Studio

**What to build:** Build `Classroom → Reports` (**Report Studio**) on desktop—delivering a focused **Class Stepper**, **Start Report Cycle** batch window initialization, side-by-side **Section View** synced cleanly to `### <Section Name>` Markdown headings inside `monthly_reports.draft_text` (with a 1-click **Full Markdown** toggle and Plain Text / Markdown export), interactive **Collation Groups** (**Progressions** & **Duplicate Clusters**), cross-report **Quote** reuse warnings, `teacher_edited` protection, and dirty-safe live refresh.

**Blocked by:** 01: Desktop Classroom Shell, Students Roster, Learning Domains & Report Sections; 02: Desktop Daily Log, Triple-Entry Quick Capture, Coverage Radar & Student Peek

**Status:** resolved

- [ ] **Class Stepper, Cycle / History picker & Start Report Cycle:**
  - Top **Class Stepper** (`← Student (i of N) →`) with a quick student dropdown displaying `todo` / `draft` / `done` pills, plus a **Cycle / History** selector to browse previous report periods and a shortcut to `Configure Sections`.
  - **Start Report Cycle** modal lets the teacher choose a cutoff date (`period_end`, defaulting to today) and optional period label; **Cubby** automatically chains each active **Student**'s `period_start` to the day after their previous **Monthly Report**'s `period_end` (or a chosen start date for first-ever reports), while allowing per-student window edits.
- [ ] **Section-Synced Markdown editor & export:**
  - **Section View (default):** Pairs each **Report Section**'s collated observations (left) directly across from its narrative editor block (right), parsing `### <Section Name>` headings from `monthly_reports.draft_text` and serializing cleanly back to Markdown on save (preserving any prose outside known headings in an unsectioned block so nothing is ever lost).
  - Include a 1-click **Section View | Full Markdown** toggle, **Copy Markdown**, and **Copy Plain Text** (stripping Markdown syntax for pasting into school portals).
- [ ] **Collation Groups, Citations & cross-report Quote warnings:**
  - Sort observations in the report window under their mapped **Report Sections**, with an **Unmapped / General** bucket so untagged notes are never hidden.
  - Allow grouping observations into a **Progression** (with editable growth summary) or **Duplicate Cluster**, **Unfolding** any grouped observation (persisting a durable override), and toggling **Cite / Mark Used** (`report_observations`).
  - Flag any **Quote** already cited in an earlier **Monthly Report** with a clear `⚠ Used in <Previous Period>` warning badge.
- [ ] **Status transitions, `teacher_edited` flag & dirty-safe live refresh:** Manual narrative edits automatically mark `teacher_edited = true`; **Mark Done ✓** toggles `done` status (reopenable anytime). When `vault_db_watcher` detects an external update (e.g., from desktop MCP or iPhone sync), auto-refresh clean reports immediately, or preserve unsaved keystrokes in a dirty editor while showing a non-intrusive *"External update available — Reload"* banner.
- [x] **Verification:** Rust session-protocol tests cover cycle auto-chaining, hydrated section collation, Collation Group/override ops, and Quote reuse metadata; desktop `npm run check` + `npm test` verify the pure Markdown section-sync round-tripper and full **Report Studio** flows through the real Rust stdio bridge.

## Comments

- Resolved on `feat/unified-classroom-hub-phase-2` (merged at `1a68100`; post-review hardening at `1774ed3`).
