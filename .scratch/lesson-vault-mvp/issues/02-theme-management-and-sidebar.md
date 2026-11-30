# 02: Theme management & sidebar navigation

**What to build:** Give the teacher full control over curriculum **Themes** in the dark left sidebar — creating new **Themes** with a name, icon, and color accent, renaming or editing their icon/color, dragging to reorder them, deleting them safely, and clicking between **All Lessons**, **Unassigned**, and any **Theme** to update the active view header.

**Blocked by:** 01 (Vault picker & app walking skeleton)

**Status:** resolved

- [x] The dark left sidebar displays **All Lessons**, **Unassigned**, and the ordered list of **Themes** with each **Theme**'s chosen icon and color accent.
- [x] The user can create a **Theme** with a name, icon (from a curated icon set), and color accent, and it appears immediately in the sidebar and persists across **Vault** reopens.
- [x] The user can rename a **Theme** and change its icon or color accent at any time.
- [x] The user can drag to reorder **Themes** in the sidebar and the updated order persists in the **Vault**.
- [x] Deleting a **Theme** removes only the **Theme** and its links — it never deletes any **Lessons** associated with it (verified in `db` and `vault` tests once **Lesson** links exist, and guarded with appropriate foreign-key rules from the start).
- [x] Selecting **All Lessons**, **Unassigned**, or a specific **Theme** updates the active sidebar highlight and main content heading cleanly.
- [x] Rust tests (`db` + `vault`) and frontend Vitest + Testing Library tests (through the in-memory `VaultAdapter`) cover **Theme** CRUD, ordering persistence, and sidebar navigation.

## Comments

- Resolved on integration branch `feat/lesson-vault-mvp` (merge commit `3f15afa`).
