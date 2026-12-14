# 02: Desktop Daily Log, Triple-Entry Quick Capture, Coverage Radar & Student Peek

**What to build:** Deliver the complete desktop **Daily Log** experience—featuring triple-entry quick observation capture (`⌘K` leading `@`, global `⌘J` modal, and compact inline **Daily Log** composer) powered by Phase 1's pure-Rust `@Student`/`#domain` parser, an open-window **Coverage Radar**, a filterable chronological observation stream with inline editing/deletion, a live right-hand **Student Peek** drawer, and automatic refresh when external sync or MCP writes to the **Vault**.

**Blocked by:** 01: Desktop Classroom Shell, Students Roster, Learning Domains & Report Sections

**Status:** resolved

- [ ] **Triple-entry Quick Capture & Command Palette integration:**
  - Keep `⌘K` as **Cubby**'s Global Command Palette while extending search to index active **Students** and **Observations** and adding Classroom navigation/action commands (including Vim `g`-chords). Typing a leading `@` inside `⌘K` flips it immediately into Quick Observation Capture with `↵` to log without leaving the current screen.
  - Add global `⌘J` opening a focused Quick Capture modal from any workspace, supporting `@Student` notes, whole-**Class** notes (zero students), **Quote** / **Milestone** / **Starred** toggles, optional **Context**, and date/time override.
  - Add a compact single-line composer at the top of **Daily Log** that expands on focus with the same controls.
- [ ] **Rust-backed `@`/`#` parser, autocomplete & ambiguity guardrails:** Expose Phase 1's pure-Rust parser and inline autocomplete over the desktop session protocol (never duplicating parser logic in TypeScript). Show live clean-prose previews, render 1-click disambiguation candidate pills for ambiguous `@` mentions (blocking accidental save until resolved or dismissed as plain text), and prompt explicitly for unknown `#` tokens (*Keep as plain text* or *Create Learning Domain*).
- [ ] **Open-window Coverage Radar:** Display per-**Student** observation counts against the **Class**'s `coverage_radar_target`, defaulting to each **Student**'s open reporting window (day after their previous **Monthly Report** `period_end`, falling back to the last 30 days if none) with a subtle window switcher (`Since last report`, `Last 30 days`, `Last 14 days`) and filter chips (`Needs Notes`, `No Quote Yet`, `All`).
- [ ] **Daily Log feed & Live Student Peek drawer:** Render chronological **Observations** with search and filters (student, **Learning Domain**, **Quotes**, **Milestones**, starred) plus inline edit and confirmed delete. Clicking any **Student** pill in the **Coverage Radar** or **Daily Log** opens a right-hand **Student Peek** drawer showing their window count vs target, **Quotes** (marking already-used vs unused), recent **Observations**, `+ Log for [Name]`, and `Open Monthly Report →` without leaving **Daily Log**.
- [ ] **Live refresh:** Refresh **Daily Log**, **Coverage Radar**, and **Student Peek** automatically when `vault_db_watcher` detects incoming iPhone sync or desktop MCP updates.
- [x] **Verification:** Rust session-protocol tests cover observation CRUD, parser/autocomplete IPC, and open-window Coverage Radar math; desktop `npm run check` + `npm test` verify all three capture entry points, ambiguity handling, Radar filters, Student Peek, and live refresh against the real Rust stdio bridge.

## Comments

- Resolved on `feat/unified-classroom-hub-phase-2` (merged at `caead06`; post-review hardening at `1774ed3`).
