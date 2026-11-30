# 02: Reusable Asset model, Vault migration, and Lessons | Assets Theme tab

**What to build:** Upgrade **Assets** from single-**Lesson**-owned files to first-class, reusable **Vault** items organized across zero, one, or many **Lessons**, **Themes**, and shared **Tags** (per ADR-0003), with automatic seamless migration for existing **Vaults** and a **Theme**-first **`Lessons | Assets`** workspace switcher. After this tracer bullet, opening an existing or new **Vault** migrates legacy data and disk paths safely, clicking any **Theme** (or **All** / **Unassigned**) lets a teacher switch between its **Lessons** and its **Assets** in Grid or List view, files imported inside a **Lesson** automatically snapshot that **Lesson**'s **Themes** so they immediately appear in the **Theme**'s **Assets** tab, removing an **Asset** inside a **Lesson** unlinks it (falling back the cover if needed) instead of trashing it, and deleting a **Lesson** or **Theme** never deletes shared **Asset** files on disk.

**Blocked by:** 01: Prefactor — Split Tauri command layer into domain submodules

**Status:** resolved

- [x] Database schema v2 rebuilds **Assets** with editable `title`, `notes_markdown`, nullable `filename` and `relative_path` (enforcing via check constraint that `text` **Assets** have null file fields and non-`text` **Assets** have non-null file fields), `kind` supporting `image`, `pdf`, `audio`, `text`, and `other`, and `updated_at`, alongside many-to-many join tables linking **Assets** to **Lessons**, **Themes**, and shared **Tags**.
- [x] Opening an existing v1 **Vault** automatically migrates all existing **Assets** (`title = filename`), preserves all **Lesson** links and explicit cover selections, backfills each migrated **Asset**'s **Themes** from its original **Lesson**'s **Themes**, and relocates legacy per-**Lesson** disk files into asset-scoped **Vault** folders (`assets/<asset_id>/<filename>`) while cleaning up empty legacy folders and tolerating externally missing files without error.
- [x] Deleting a **Lesson** never touches files on disk and keeps all linked **Assets** intact in the **Vault** and in any other **Lessons**.
- [x] Deleting a **Theme** never deletes **Lessons** or **Assets** (any item with zero remaining **Themes** appears in **Unassigned**), and the **Theme** deletion confirmation dialog reflects that both **Lessons** and **Assets** remain safe.
- [x] Shared **Tag** orphan pruning deletes a **Tag** only when it is referenced by neither any **Lesson** nor any **Asset**.
- [x] **Theme** summaries accurately expose both **Lesson** and **Asset** counts without multi-join duplication.
- [x] Importing files inside a **Lesson** snapshots that **Lesson**'s current **Themes** onto the newly created **Assets** (remaining independent of subsequent **Theme** edits on the **Lesson**), and removing an **Asset** inside **Lesson** detail unlinks it from that **Lesson** only (clearing and falling back the **Lesson** cover if it matched).
- [x] Left sidebar renames **All Lessons** to **All**, and the main header displays a **`Lessons | Assets`** segmented tab switcher across **All**, **Unassigned**, and every **Theme**, preserving Grid/List browsing on the **Assets** tab (displaying thumbnails/type badges, title, **Theme** chips, **Tag** pills, and linked **Lesson** count).
- [x] Rust (`Vault` + `FakeTrashAdapter` + migration tests) and frontend (`App` + `VaultStore` against `InMemoryVaultAdapter`) tests verify migration, unlink vs. Lesson deletion invariants, Theme snapshotting, and `Lessons | Assets` browsing.

## Comments

- Resolved on integration branch `feat/standalone-reusable-assets` (merge commit `1eca7af`).
