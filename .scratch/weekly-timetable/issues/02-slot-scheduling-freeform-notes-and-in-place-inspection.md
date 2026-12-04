# 02: Slot scheduling (Lessons, Assets, Asset Groups, freeform notes) & in-place inspection

**What to build:** Make every **Slot** on a **Timetable Week** interactive so teachers can populate their week with any ordered mix of reusable **Lessons**, standalone **Assets** (such as a song or book), and **Asset Groups** via an inline `+` searchable picker inside each **Slot**, as well as add or edit lightweight freeform notes (such as *"Leo's Birthday"* or *"Bring raincoats"*) on any **Slot**—including *"no plan needed"* **Slots** with no hard blocking. Each placed item renders as a scannable chip showing its **Theme** color accent, distinct **Lesson** / **Asset** kind / **Asset Group** icon, title, compact **Prop** or file count, and quick remove control. Clicking a placed **Asset** or **Asset Group** opens its existing inspector drawer (with previews and Quick Look) right over the **Timetable**; clicking a placed **Lesson** opens **Lesson** detail with a back button returning straight to that exact **Timetable Week**.

**Blocked by:** 01 (Timetable shell, Schedule Template editor & week navigation)

**Status:** resolved

- [x] Adding a **Lesson**, standalone **Asset**, **Asset Group**, or freeform note to an untouched week lazily materializes that **Timetable Week** snapshot (`ADR-0009`) and persists the change inside the **Vault** database.
- [x] Any **Slot**—including one flagged *"no plan needed"*—accepts zero, one, or multiple items mixing **Lessons**, standalone **Assets**, and **Asset Groups** in preserved order, plus an optional freeform note.
- [x] The same **Lesson**, **Asset**, or **Asset Group** can be placed freely across multiple **Slots** in the same week and across different **Timetable Weeks** without duplicating the underlying **Vault** record.
- [x] Every **Slot** exposes an inline `+` quick-pick popover searching across **Lessons**, standalone **Assets**, and **Asset Groups**, an inline freeform note editor, and per-item remove (`×`) actions that remove only the **Timetable** placement without deleting the item from the **Vault**.
- [x] Placed chips display the item's **Theme** color accent (reusing configured **Theme** colors when assigned), a distinct visual icon for **Lesson**, **Asset** kind (audio, PDF, image, Office, text, other), or **Asset Group**, and a compact **Prop** count (for **Lessons**) or member file count (for **Asset Groups**).
- [x] Clicking a placed **Asset** or **Asset Group** opens its existing inspector drawer (including inline previews and macOS Quick Look) directly over the **Timetable** without losing week context.
- [x] Clicking a placed **Lesson** opens **Lesson** detail while preserving the active **Timetable** navigation and selected week start date, so clicking Back returns straight to that exact **Timetable Week**.
- [x] Deleting a **Lesson**, **Asset**, or **Asset Group** (or ungrouping an **Asset Group**) elsewhere in the **Vault** cascades removal of its placements across all **Timetable Weeks** cleanly with zero ghost entries; moving a standalone **Asset** into an **Asset Group** keeps existing **Asset** placements valid.
- [x] All mutations reconcile through `GetVaultSnapshot` (`ADR-0005`) and keep generated `tauri-specta` TypeScript bindings in sync (`ADR-0004`).
- [x] Verified with Rust `Vault` / `VaultSession` placement and cascade-cleanup tests (`TempDir`) plus full-stack Svelte integration tests backed by the real Rust stdio bridge and `MockDesktopShellAdapter` / `MockPdfRenderer`.

## Comments

- Resolved on integration branch `feat/weekly-timetable` (commit `88e70a8`; code-review refinements in `ea1123a`).
