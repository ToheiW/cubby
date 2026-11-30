# 07: Lesson-first linking (Link Existing Asset modal inside Lesson Detail)

**What to build:** Complement the inspiration-first **Assets** tab flow by letting teachers who are already drafting or editing a **Lesson** pull any existing **Vault** **Asset** (file or text-only) directly into that **Lesson** via a searchable, **Theme**- and **Tag**-filterable picker modal.

**Blocked by:** 02: Reusable Asset model, Vault migration, and Lessons | Assets Theme tab; 05: Assets filter bar (Multi-Tag AND, Kind, Unused) and expanded Search

**Status:** resolved

- [x] **Lesson** detail displays a **`Link Existing Asset…`** button alongside the split **`Add Files | ▾`** button and **`New Text Asset`** button.
- [x] Opening **`Link Existing Asset…`** displays a searchable modal defaulting to the **Lesson**'s first **Theme** (or **All** if the **Lesson** is **Unassigned**), switchable to any **Theme**, **All**, or **Unassigned**, with **Tag** pills, kind filter, and instant search.
- [x] **Assets** already linked to the open **Lesson** are clearly marked as already linked and cannot be duplicated.
- [x] Selecting one or more unlinked **Assets** and confirming links them to the **Lesson**, immediately updates the **Lesson**'s **Assets** list, auto-selects a cover thumbnail if the **Lesson** did not yet have one, and updates **Bundle** size estimates if the **Lesson** is in the **Bundle**.
- [x] Frontend `App` / `VaultStore` tests verify opening the modal with default **Theme** scope, filtering by **Theme**/**Tag**/search, marking already-linked **Assets**, and linking newly selected **Assets**.

## Comments

- Resolved on integration branch `feat/standalone-reusable-assets` (merge commit `8f3bd1d`).
