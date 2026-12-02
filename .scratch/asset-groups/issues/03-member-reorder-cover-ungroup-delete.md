# 03: Member Reordering, Group Cover Selection, Remove, Ungroup & Delete

**What to build:** Complete the maintenance and safe-lifecycle controls for **Asset Groups** so teachers can organize members inside a group and dissolve or delete groups without ever risking silent data loss. Inside the **Asset Group** Inspector, teachers can drag-to-reorder member **Assets**, pick or clear an explicit visual cover for the group (falling back automatically to the first visual member), remove individual members back to standalone (copying the group's **Themes** and **Tags** onto the released **Asset**), explicitly **Ungroup** the group (returning all members to standalone with the group's **Themes** and **Tags** and converting any **Lesson** links to the group into individual **Lesson** links to its members), or **Delete Asset Group** via a confirmation dialog listing affected **Lessons** with a clear choice between **Ungroup & keep files** and **Delete group & all N Assets**.

**Blocked by:** 01 (Tracer Bullet — Create, Display & Inspect Asset Groups in the Assets Tab)

**Status:** resolved

- [x] Inside the **Asset Group** Inspector, dragging member rows reorders them smoothly (with optimistic visual reorder before snapshot sync per ADR-0005) and persists the new `group_sort_order` across reloads.
- [x] Inside the **Asset Group** Inspector, any non-missing visual member (**image** or **pdf**) can be chosen as the group's explicit cover (reflected immediately on the stacked Grid card and auto-cover fallback), and removing or deleting the current cover clears `cover_asset_id` so the cover falls back cleanly to the next visual member.
- [x] Removing an individual member **Asset** from an **Asset Group** returns it to the top-level **Assets** view as a standalone **Asset** carrying a copy of the group's current **Themes** and **Tags** without deleting its file on disk.
- [x] Removing or deleting members down to 1 or 0 items keeps the **Asset Group** alive (no auto-dissolve), preserving its title, notes, **Themes**, **Tags**, and **Lesson** links.
- [x] Clicking **Ungroup** dissolves the **Asset Group**, releases every member back to standalone with the group's **Themes** and **Tags**, and converts every `lesson_asset_groups` link into ordered individual `lesson_assets` links (idempotently without duplicating any member already linked to a **Lesson**) so no **Lesson** loses its files.
- [x] Clicking **Delete Asset Group** (from the Inspector footer or card hover delete button) opens a confirmation dialog listing affected **Lessons** and offering **Ungroup & keep files** (safe dissolve) and **Delete group & all N Assets** (moves every member file to macOS Trash via the trash adapter, removes the group and member records, and prunes newly orphaned **Tags**).
- [x] Verified with Rust domain tests (reorder persistence, cover fallback, Theme/Tag copy-back, Ungroup Lesson-link conversion, Delete both modes with fake trash assertions) and full-app Vitest tests over the stdio bridge.

## Comments

- Resolved on integration branch `feat/asset-groups` (commit `863f7a1`; code review refinements in `6b4977b`).
