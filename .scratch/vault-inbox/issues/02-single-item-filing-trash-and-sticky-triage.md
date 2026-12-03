# 02: Single-item filing, Trash & sticky triage flow

**What to build:** Enable rapid single-item triage from the **Inbox** right-hand stage so a teacher can classify a previewed file with one-click **Theme** and **Tag** chips (plus inline new **Tag** creation), optional editable title and notes, optional **Lesson** link, and optional **Asset Group** assignment (new or existing), then press **File & Next** (`⌘↵`) to atomically move the file from `vault/inbox/` into `assets/<asset_id>/<filename>`, remove it from the **Inbox**, and immediately advance to the next item in the queue. Include an opt-in **"Keep selection for next"** toggle for repetitive folder triage, a **Move to Unassigned** action for filing without **Themes**/**Tags**, and a **Trash** action that moves the file to macOS Trash and prunes now-empty subfolders inside `vault/inbox/`.

**Blocked by:** 01: Inbox scanning, sidebar badge & Split-Triage shell

**Status:** resolved

- [x] The right-hand single-item triage panel provides toggleable **Theme** chips, toggleable **Tag** chips with inline creation of new **Tags**, optional editable **Asset** title (defaulting to the filename stem) and notes, optional **Lesson** selector, and optional **Asset Group** selector (existing **Asset Group** or new **Asset Group** title).
- [x] **File & Next** (and `⌘↵` keyboard shortcut) is enabled once at least one **Theme**, **Tag**, **Lesson**, or **Asset Group** is chosen; triggering it moves the file from `vault/inbox/...` into `assets/<asset_id>/<filename>`, creates the **Asset** in `vault.db` with all staged metadata/links, updates the **Inbox** badge and organized **Assets** views via snapshot sync, and auto-advances selection to the next remaining queue item.
- [x] Adding an **Inbox** item to an existing **Asset Group** honors `ADR-0006` (the **Asset Group** owns **Themes** and **Tags** while grouped); creating a new **Asset Group** from the **Inbox** item assigns the staged **Themes** and **Tags** to the new **Asset Group**.
- [x] Enabling the opt-in **"Keep selection for next"** toggle (off by default) preserves the chosen **Themes** and **Tags** onto the next item after **File & Next** (while resetting per-item title/notes); disabling it returns to clearing selections after each file; switching **Vaults** resets sticky state.
- [x] Clicking **Move to Unassigned** promotes the item into `assets/<asset_id>/<filename>` with zero **Themes** and **Tags** (so it appears under `Unassigned` and `All`) and advances to the next queue item.
- [x] Clicking **Trash** moves the file out of `vault/inbox/` via `TrashAdapter` (never permanent unlink), updates the badge, and advances to the next queue item.
- [x] Filing or trashing the last remaining file in any nested subfolder inside `vault/inbox/` automatically prunes now-empty ancestor subfolders while never deleting `vault/inbox/` itself.
- [x] If the database transaction fails during promotion, the relocated file is rolled back cleanly to its original location in `vault/inbox/` and any empty `assets/<asset_id>/` directory is cleaned up.
- [x] Path-traversal or non-existent `relativePath` inputs to filing or trash mutations are rejected cleanly.
- [x] Removing all **Themes** and **Tags** from a previously filed **Asset** later leaves it in `assets/<asset_id>/<filename>` under `Unassigned` and never moves it back into `vault/inbox/`.
- [x] Verified with Rust `Vault` / `VaultSession` tests (including rollback and `FakeTrashAdapter`) and full-stack frontend integration tests through the real Rust stdio bridge.

## Comments

- Resolved on integration branch `feat/vault-inbox` (commit `d34bf82`, merged in `cdb16d2`; code-review refinements in `7001659`).
