# 01: Calendar Vault foundation, IPC contract, and workspace shell

**What to build:** Establish the complete end-to-end tracer bullet for **Calendar Events** and **Todos** across the **Vault** SQLite schema, Rust domain layer, `tauri-specta` IPC & stdio session bridge, **Vault** snapshot sync (`ADR-0005`), frontend store, sidebar navigation, and an initial working **Calendar** workspace shell. After this ticket lands, a teacher can open **Calendar** from the sidebar, see any **Calendar Events** and **Todos** persisted in the active **Vault** (isolated per **Vault** and refreshed via live sync), and all downstream UI, **Timetable**, and MCP tickets can build directly on the typed contract.

**Blocked by:** None (can start immediately)

**Status:** ready-for-agent

- [ ] Additive SQLite migration `8` creates `calendar_events` and `calendar_todos` tables (with `ON DELETE SET NULL` on `event_id`, indexes, and additive-friendly schema) and runs cleanly on both fresh and pre-existing **Vaults**.
- [ ] Dedicated Rust **Vault** calendar submodule implements full validated CRUD and queries for **Calendar Events** (`create`, `update`, `delete` with `deleteLinkedTodos` opt-in, `duplicate`, range overlap query sorted deterministically by start date / span length desc / start time / title) and **Todos** (`create`, `update`, `set_completed`, `reorder`, `delete`, `clear_completed`, list), enforcing all domain invariants from the spec (ISO dates, `endDate >= startDate`, optional `HH:MM` time range validation, curated 10-color swatch validation, explicit uninherited `dueDate`, rescheduling leaving linked **Todo** due dates intact, and default unlink on event delete).
- [ ] **Vault** snapshot includes `calendarEvents` and `calendarTodos` so opening/switching **Vaults** and `vault.db` live-sync refresh calendar state automatically.
- [ ] Dedicated Tauri command submodule, `tauri-specta` bindings, thin Rust stdio session bridge, and TypeScript `VaultClient` expose all calendar operations end-to-end.
- [ ] Sidebar includes a top-level **Calendar** entry next to **Timetable** (with a quiet count badge when overdue + due-today open **Todos** > 0), and selecting it mounts a dedicated **Calendar** workspace shell backed by a reactive **Calendar** store showing real persisted **Calendar Events** and **Todos** for the displayed month.
- [ ] Rust unit tests cover migration `8` and every **Calendar Event** / **Todo** invariant, and Rust-backed Vitest integration tests verify sidebar navigation, badge count, per-**Vault** isolation, live snapshot sync, and real round-trip rendering.
