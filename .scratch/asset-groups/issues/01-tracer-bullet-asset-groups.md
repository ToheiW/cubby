# 01: Tracer Bullet — Create, Display & Inspect Asset Groups in the Assets Tab

**What to build:** Establish the end-to-end **Asset Group** foundation across SQLite migration v3, the Specta IPC & snapshot reconciliation contract, the reactive store, and the **Assets** tab UI. Teachers can select two or more standalone **Assets** and click **Group** in the floating selection bar (creating a flat, exclusive **Asset Group** that inherits the union of their **Themes** and **Tags** and collapses those members out of the top-level **Assets** view) or click **New Group** in the **Assets** top bar (creating an empty **Asset Group** inheriting the active **Theme** and **Tag** scope). **Asset Groups** render as stacked cards in the **Assets** Grid and as collapsed-by-default inline expandable rows in the **Assets** List, and clicking an **Asset Group** opens the slide-over **Asset Group** Inspector drawer where teachers can edit title and Markdown notes with autosave, manage **Themes** and **Tags**, view ordered members, and click any member to drill into its preview/notes with a back button returning to the parent group.

**Blocked by:** None (can start immediately)

**Status:** resolved

- [x] Opening an existing v2 **Vault** automatically runs SQLite migration v3 (`asset_groups`, `asset_group_themes`, `asset_group_tags`, `lesson_asset_groups`, and nullable `group_id` + `group_sort_order` on `assets`) with foreign-key verification and zero data loss, while keeping all existing file **Assets** at their unchanged asset-scoped paths on disk (per ADR-0003).
- [x] Creating an **Asset Group** from 2+ selected standalone **Assets** via **Group** in the floating selection bar atomically assigns those **Assets** to the new group, populates the group with the union of their **Themes** and **Tags**, clears member-level **Themes**/**Tags**, removes those members from the top-level **Assets** grid/list, and opens the **Asset Group** Inspector with the title focused.
- [x] Clicking **New Group** in the **Assets** top bar creates an empty 0-member **Asset Group** inheriting the active **Theme** (and active **Tag** filters) and opens the **Asset Group** Inspector with the title focused.
- [x] In the **Assets** Grid, each **Asset Group** renders as a stacked card showing a cover or up-to-4-item visual collage, a `GROUP` + item count badge, truncated title, **Theme** chips, **Tag** pills, a notes indicator when the group has notes, a missing-file warning badge if any member file is missing on disk, its linked **Lesson** count badge, and a selection checkbox.
- [x] In the **Assets** List, each **Asset Group** renders as a single collapsed row (`▸ Title · N items`) by default with an inline expand/collapse chevron revealing ordered member **Assets** underneath; clicking the group row opens the **Asset Group** Inspector and clicking an expanded member opens that member's preview.
- [x] Inside the slide-over **Asset Group** Inspector, editing the title or Markdown notes autosaves cleanly (surfacing visible save errors on persistence failure), managing **Themes** and **Tags** updates the group and reconciles top-level counts and scoped **Tags** via the unified snapshot query (per ADR-0005), and clicking a member **Asset** drills into its full preview/notes view with a **← Back to \<Group Title\>** button.
- [x] Top-level **Vault** and **Theme** asset counts count standalone **Assets** plus **Asset Groups** cleanly, and orphan **Tag** cleanup retains any **Tag** still referenced by at least one **Lesson**, standalone **Asset**, or **Asset Group**.
- [x] Verified end-to-end with Rust migration/domain tests and full-app Vitest tests running over the real Rust stdio test bridge (per ADR-0004).

## Comments

- Resolved on integration branch `feat/asset-groups` (commit `ad08bbb`; code review refinements in `6b4977b`).
