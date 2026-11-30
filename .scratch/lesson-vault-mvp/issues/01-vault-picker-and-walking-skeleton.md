# 01: Vault picker & app walking skeleton

**What to build:** Launch the macOS desktop application for the first time with an Obsidian-style **Vault** picker that lets a teacher create a brand-new empty self-contained **Vault** folder or open an existing **Vault** folder. Once opened, the app remembers that **Vault** across restarts, allows switching to another **Vault** later, and displays the base modern macOS shell (dark left sidebar with **All Lessons** and **Unassigned** navigation items, top bar, and a clean empty main content area with no fake sample data).

**Blocked by:** None (can start immediately)

**Status:** resolved

- [x] Project scaffold is wired across all seven agreed seams (Rust `db`, `vault`, `tauri`; Frontend `types`, `adapter`, `store`, `components`) using Tauri v2, Svelte 5 (Runes), TypeScript, Tailwind CSS, and bundled `rusqlite` with embedded forward-only SQL migrations, WAL mode, and foreign keys enabled.
- [x] First launch with no saved **Vault** path displays the **Vault** picker offering "Create New Vault" and "Open Existing Vault" via native macOS folder selection.
- [x] Creating a **Vault** initializes its SQLite database inside the selected folder and lands on a clean empty state (no pre-seeded sample **Lessons**).
- [x] Reopening an existing **Vault** folder loads its persisted metadata without data loss; launching the app again automatically reopens the last active **Vault** (falling back to the picker with a clear message if that folder no longer exists).
- [x] A **Vault** switcher control in the shell lets the user open a different existing **Vault** or create a new one at any time without restarting.
- [x] Automated test harnesses are green from day one: Rust tests verify creating and reopening a **Vault** against a real temporary directory and real SQLite database, and Vitest + Testing Library tests verify the first-launch picker, auto-open, and **Vault** switching flows through an in-memory `VaultAdapter`.

## Comments

- Resolved on integration branch `feat/lesson-vault-mvp` (merge commit `c45a639`).
