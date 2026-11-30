# 06: Persistent multi-select in Assets tab — Create Lesson, Add to Lesson, and bulk Tag/Theme

**What to build:** Deliver the core inspiration-to-**Lesson** workflow: let teachers check **Assets** across multiple filter/search passes inside a **Theme** (for example checking a `#worksheet`, switching to `#game` and checking a physical game, then switching to `#craft` and checking a template) with their selection preserved, and turn that selection into a brand-new **Lesson**, add it to an existing **Lesson**, or batch-tag/theme a fresh drop of files in one click.

**Blocked by:** 02: Reusable Asset model, Vault migration, and Lessons | Assets Theme tab; 05: Assets filter bar (Multi-Tag AND, Kind, Unused) and expanded Search

**Status:** resolved

- [x] Every **Asset** card and list row in the **Assets** tab includes a selection checkbox whose selected state persists across **Tag**, kind, **Unused**, and search filter changes (clearing only on explicit Clear, **Vault** switch, or completion of a **Lesson** creation/linking action).
- [x] When one or more **Assets** are selected, a floating bottom action bar displays the selection count alongside **`Create Lesson`**, **`Add to Existing Lesson…`**, bulk **`Add Tags / Themes`**, and **`Clear`**.
- [x] Clicking **`Create Lesson`** atomically creates a new **Lesson** pre-assigned to the active **Theme** (or shared **Themes** across selected **Assets** when in **All**), links all selected **Assets** in selection order, copies the union of the selected **Assets**' **Tags** onto the new **Lesson**, clears selection, and opens the new **Lesson** in **Lesson** detail.
- [x] Clicking **`Add to Existing Lesson…`** opens a searchable **Lesson** picker that links all selected **Assets** idempotently (skipping duplicates without error) and refreshes linked counts and **Bundle** estimates if affected.
- [x] Bulk **`Add Tags / Themes`** lets teachers attach one or more **Tags** or **Themes** to all selected **Assets** at once (ideal right after dropping a batch of files).
- [x] Rust database/`Vault` tests and frontend `App` / `VaultStore` tests verify persistent selection across filter switches, **`Create Lesson from X Assets`** (verifying **Theme**, linked **Assets**, and union of **Tags**), **`Add to Existing Lesson…`** idempotency, and bulk **Tag**/**Theme** operations.

## Comments

- Resolved on integration branch `feat/standalone-reusable-assets` (merge commit `ba8f4e1`).
