# 03: Collapsible Library drawer, Unscheduled Tray & drag-and-drop scheduling

**What to build:** Give teachers a fast visual planning and reshuffling workflow on the **Timetable** by adding the per-week **Unscheduled Tray**, a collapsible **Library** drawer, and full drag-and-drop across the week. Teachers can open the **Library** drawer to browse and filter **Lessons**, standalone **Assets**, and **Asset Groups** by item type, **Theme**, **Tag**, and live search (without affecting main sidebar filters), drag items straight onto any **Slot** or into the **Unscheduled Tray**, add items directly to the **Unscheduled Tray** via inline `+`, reorder items inside any **Slot** or the **Unscheduled Tray**, and drag placed items freely between **Slots** and the **Unscheduled Tray** as plans evolve.

**Blocked by:** 02 (Slot scheduling (Lessons, Assets, Asset Groups, freeform notes) & in-place inspection)

**Status:** resolved

- [x] A dedicated read query powers the **Timetable** **Library** drawer, filtering across **Lessons**, standalone **Assets**, and **Asset Groups** by item type (`All | Lessons | Assets | Asset Groups`), **Theme**, **Tag**, and search query without modifying global sidebar `NavSelection` or library filters.
- [x] The collapsible **Library** drawer toggles cleanly from the **Timetable** header, shows scannable **Theme** colors and item-type badges, supports dragging any item onto any **Slot** or the **Unscheduled Tray**, and offers a one-click action to add an item to the **Unscheduled Tray**.
- [x] Each **Timetable Week** renders an **Unscheduled Tray** strip/panel clearly indicating that its items are included under `Unscheduled_Assets/` on export, supporting inline `+` quick-pick, click-to-inspect (**Asset** / **Asset Group** inspector or **Lesson** detail with back link), remove (`×`), and automatic cascade cleanup if referenced items are deleted from the **Vault**.
- [x] A unified atomic move/reorder mutation supports reordering items within a **Slot**, reordering within the **Unscheduled Tray**, moving items between any two **Slots** (same or different days), moving items from a **Slot** into the **Unscheduled Tray**, and dragging items from the **Unscheduled Tray** into any **Slot**.
- [x] Drag-and-drop moves and reorders apply optimistically for snappy visual feedback and reconcile cleanly through `GetVaultSnapshot` (`ADR-0005`), preserving exact persisted ordering across week navigation and reloads.
- [x] Dropping a **Library** item onto an untouched **Timetable Week** (in either a **Slot** or the **Unscheduled Tray**) lazily materializes that week's snapshot (`ADR-0009`).
- [x] Verified with Rust `Vault` / `VaultSession` move, reorder, and library-picker tests (`TempDir`) plus full-stack Svelte drag-and-drop and filter integration tests backed by the real Rust stdio bridge (`MockDesktopShellAdapter`).

## Comments

- Resolved on integration branch `feat/weekly-timetable` (commit `95a4c9f`; code-review refinements in `ea1123a`).
