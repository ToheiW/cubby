# 01: Timetable shell, Schedule Template editor & week navigation

**What to build:** Create the foundational weekly **Timetable** workspace across the **Vault** database, Rust backend, generated IPC bindings, and desktop UI. Teachers can click **Timetable** in the top section of the left sidebar (alongside **Inbox**) to open the current calendar week (starting Monday) with `<` Previous Week, **Today**, and `>` Next Week navigation, view a calm first-run setup prompt (with an optional one-click starter kindergarten schedule) when no daily rows exist yet, and open **Edit Schedule** to configure their normal yearly **Schedule Template** (active weekdays defaulting to Monday–Friday, shared daily time rows with start time, optional end time, and optional row default label, plus per-weekday **Slot** label overrides and soft *"no plan needed"* flags). Teachers can also set an optional week title/note on any week—lazily materializing that **Timetable Week**'s snapshot per `ADR-0009` so untouched future weeks continue inheriting live **Schedule Template** updates while materialized weeks keep their saved layout intact.

**Blocked by:** None (can start immediately)

**Status:** resolved

- [x] An additive SQLite migration creates the **Schedule Template** and **Timetable Week** tables inside the **Vault** database (`ADR-0002`) so both newly created and pre-existing **Vaults** open cleanly with zero impact on existing **Lessons**, **Themes**, **Tags**, **Props**, **Assets**, **Asset Groups**, or **Inbox**.
- [x] Reading an untouched **Timetable Week** projects the active **Schedule Template** without writing rows to SQLite, and subsequent **Schedule Template** edits immediately update every untouched week.
- [x] Mutating a **Timetable Week** (such as setting its optional week title/note) atomically materializes its snapshot of active days, daily time rows (preserving source template row linkage), and **Slot** metadata (`ADR-0009`), isolating that week from future **Schedule Template** edits.
- [x] Saving edits to the **Schedule Template** preserves row identifiers for edited/reordered existing rows, supports active weekday toggles (Monday–Friday default, Saturday/Sunday toggleable), start time + optional end time + optional default row label, and per-weekday **Slot** label overrides + soft *"no plan needed"* flags.
- [x] `NavSelection` supports `timetable`, `GetVaultSnapshot` reconciles the active **Schedule Template** and resolved **Timetable Week** for the requested Monday week start under a single SQLite lock (`ADR-0005`), and `tauri-specta` TypeScript bindings stay up to date (`ADR-0004`).
- [x] The left sidebar displays **Timetable** as a top-level item alongside **Inbox**; opening it hides the library `Lessons | Assets` tab switcher and manual **Bundle** drawer toggle, opens directly to the current Monday–Sunday week, and displays `<`, **Today**, `>`, formatted date range, inline week title/note editor, and **Edit Schedule**.
- [x] When the **Schedule Template** has no daily time rows yet, the **Timetable** displays a calm first-run setup state with **Edit Schedule** and a one-click editable kindergarten starter schedule preset.
- [x] The weekly grid renders active weekdays as columns and daily time rows as rows, displaying each **Slot**'s effective label (per-weekday override falling back to row default) and rendering *"no plan needed"* **Slots** in a visually quieter style.
- [x] Switching **Vaults** resets transient **Timetable** navigation state cleanly and loads the newly opened **Vault**'s **Schedule Template** and **Timetable Weeks**.
- [x] Verified with Rust `Vault` / `VaultSession` migration and lazy-snapshot tests (`TempDir`) plus full-stack Svelte integration tests backed by the real Rust stdio bridge (`MockDesktopShellAdapter`, deterministic system clock, zero TypeScript **Vault** fakes).

## Comments

- Resolved on integration branch `feat/weekly-timetable` (commit `054f80e`; code-review refinements in `ea1123a`).
