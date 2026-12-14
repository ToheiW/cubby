# 03: Desktop Unsorted Notes Inline Triage & Atomic Split

**What to build:** Surface waiting **Unsorted Notes** (synced from iPhone, captured via MCP, or pasted directly on Mac) right inside the desktop **Daily Log** with a sidebar count badge, collapsible inline triage drawer, raw paste capture, single-note **Convert**, atomic multi-observation **Split**, and **Dismiss**—guaranteeing every triaged or dismissed **Unsorted Note** clears cleanly in one transaction.

**Blocked by:** 02: Desktop Daily Log, Triple-Entry Quick Capture, Coverage Radar & Student Peek

**Status:** resolved

- [ ] **Sidebar badge & collapsible Daily Log drawer:** Show a numeric **Unsorted Notes** badge on the `Classroom` sidebar item whenever waiting notes > 0, and render a collapsible amber **Unsorted Notes** banner/drawer at the top of **Daily Log** showing each raw note, capture source, and timestamp.
- [ ] **Desktop quick dump / paste capture:** Allow saving a raw unattributed note straight to **Unsorted Notes** from the `⌘J` Quick Capture modal and via a **Paste Raw Note** action inside **Daily Log**.
- [ ] **Convert, atomic Split & Dismiss:**
  - **Convert** preloads a single observation draft backed by the Rust `@Student`/`#domain` parser (with full ambiguity/unmatched handling) and transactionally creates the **Observation** while deleting the source **Unsorted Note**.
  - **Split** lets the teacher break one multi-child raw brain-dump into 2+ structured **Observation** drafts and commit all of them while deleting the source **Unsorted Note** in a single atomic transaction (rolling back cleanly if any split item fails validation).
  - **Dismiss** deletes the **Unsorted Note** cleanly without creating an **Observation**.
- [ ] **Live sync updates:** Automatically update the badge count and inline **Unsorted Notes** queue via `vault_db_watcher` when new raw notes arrive from iPhone LAN sync or desktop MCP.
- [x] **Verification:** Rust session-protocol tests verify transactional convert, multi-observation atomic split (including rollback on invalid split), and dismiss; desktop `npm run check` + `npm test` verify the sidebar badge, drawer workflows, and live refresh through the real Rust stdio bridge.

## Comments

- Resolved on `feat/unified-classroom-hub-phase-2` (merged at `2cf6059`; post-review hardening at `1774ed3`).
