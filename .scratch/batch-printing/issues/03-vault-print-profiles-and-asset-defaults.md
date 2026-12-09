# 03: Vault Print Profiles & live per-Asset print settings (schema, engine, and Cubby UI)

**What to build:** Add reusable named **Print Profiles** inside the **Vault** and let each **Asset** link live to a **Print Profile** with optional per-**Asset** field overrides (or standalone custom print settings), complete with SQLite migration, Rust **Vault** operations, generated `tauri-specta` bindings, **Cubby** settings management for **Print Profiles**, and **Asset** Inspector print settings controls.

**Blocked by:** 01: Cargo workspace prefactor & core CUPS print crate (preset auth, IPP preflight, local printer config)

**Status:** resolved

- [x] An idempotent SQLite migration adds `print_profiles` (unique name case-insensitively, paper size, paper source/tray, copies, color mode, duplex mode, scaling mode, timestamps) and adds nullable `print_profile_id` (`ON DELETE SET NULL`) plus `print_overrides_json` to `assets` without breaking existing **Vaults**.
- [x] The Rust **Vault** engine supports creating, updating, listing, and deleting **Print Profiles**, updating an **Asset**'s `print_profile_id` and explicit field overrides, and computing each **Asset**'s resolved effective print settings (global defaults → linked **Print Profile** → explicit per-**Asset** overrides).
- [x] Updating a **Print Profile** (for example, changing *"Class Worksheet"* from 18 to 22 copies) immediately propagates to the resolved effective print settings of every linked **Asset** that has not explicitly overridden that field.
- [x] Deleting a **Print Profile** detaches all linked **Assets** cleanly (`print_profile_id` set to `NULL`) while preserving any explicit per-**Asset** field overrides and falling back to global defaults for non-overridden fields.
- [x] `VaultSnapshot` includes all **Print Profiles** (with linked **Asset** counts), and `Asset` payloads include `printProfileId`, `printOverrides`, and resolved `effectivePrintSettings` via `tauri-specta` generated TypeScript bindings.
- [x] **Cubby** exposes a **Print Profiles** management view in settings where teachers can create, edit, and delete **Print Profiles** (showing linked **Asset** count before deleting).
- [x] The **Asset** Inspector displays a **Print Settings** section where teachers can assign or unlink a **Print Profile**, override individual fields (Paper Size, Tray including Bypass Tray, Copies, Color, Duplex, Scaling) with clear inherited-vs-overridden indicators, clear individual overrides, or set standalone custom defaults without a profile.
- [x] Rust **Vault** tests and Vitest **Cubby** tests backed by the real Rust `vault_test_bridge` verify migration upgrades, **Print Profile** CRUD, live inheritance across linked **Assets**, override precedence, clean detachment on profile deletion, and **Asset** Inspector / settings UI flows.
