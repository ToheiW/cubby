# 04: In-App Drag-and-Drop Grouping on the Assets Grid & List

**What to build:** Add tactile in-app drag-and-drop grouping directly in both the **Assets** Grid and **Assets** List views. Teachers can drag any standalone **Asset** card or row onto an existing **Asset Group** card or row to add it into that group, or drag a standalone **Asset** onto another standalone **Asset** to form a brand-new **Asset Group** containing both (inheriting the union of their **Themes** and **Tags**) and immediately open the **Asset Group** Inspector with the title focused.

**Blocked by:** 02 (Add, Import, Finder-Drop & Create Text Assets Inside an Asset Group)

**Status:** resolved

- [x] Dragging a standalone **Asset** card in **Assets** Grid (or row in **Assets** List) over an existing **Asset Group** card/row highlights the target clearly, and dropping moves that **Asset** into the **Asset Group** (collapsing it out of the top-level view and syncing via snapshot).
- [x] Dragging a standalone **Asset** card/row over another standalone **Asset** card/row highlights the target clearly, and dropping creates a new **Asset Group** containing both **Assets** (inheriting the union of their **Themes** and **Tags**) and opens the **Asset Group** Inspector with the title input focused so it can be named immediately.
- [x] Dropping a card onto itself, dropping an **Asset Group** onto another card/group (respecting the flat 1-level rule), or canceling a drag produces no mutation and clears all drop-target highlights cleanly.
- [x] Normal clicking to inspect, toggling selection checkboxes, hovering delete buttons, and scrolling never trigger accidental drag-and-drop grouping.
- [x] Verified end-to-end in full-app Vitest tests across both Grid and List views via DOM drag events backed by the real Rust stdio bridge.

## Comments

- Resolved on integration branch `feat/asset-groups` (merge commit `68474a4`; code review refinements in `6b4977b`).
