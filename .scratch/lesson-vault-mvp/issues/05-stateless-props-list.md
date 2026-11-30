# 05: Stateless Props list on Lessons

**What to build:** Allow the teacher to list, edit, reorder, and remove required physical **Props** (such as *Tambourine*, *Bongo Drums*, or *Blindfolds*) directly on a **Lesson** as a clean stateless checklist-free list — ensuring reusable **Lessons** never carry stale checked-off state across teaching terms.

**Blocked by:** 03 (Lesson CRUD, visual grid/list views & M:N Theme assignment)

**Status:** resolved

- [x] The **Lesson** detail view includes a **Props** section displaying the ordered list of physical **Props** without persistent per-**Lesson** checkboxes (and the schema stores no `is_checked` column).
- [x] The user can quick-add a new **Prop** by typing a label and pressing Enter, edit an existing **Prop** inline, and delete a **Prop** with one click.
- [x] The user can drag to reorder **Props** on a **Lesson** and the updated order persists across reloads.
- [x] Deleting a **Lesson** automatically cleans up its **Props** via foreign-key cascade.
- [x] Rust tests (`db` + `vault`) and frontend Vitest + Testing Library tests (through the in-memory `VaultAdapter`) cover adding, editing, reordering, deleting, and cascading **Props**.

## Comments

- Resolved on integration branch `feat/lesson-vault-mvp` (merge commit `12f619d`).
