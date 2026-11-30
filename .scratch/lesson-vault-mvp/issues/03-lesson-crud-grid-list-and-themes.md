# 03: Lesson CRUD, visual grid/list views & M:N Theme assignment

**What to build:** Let the teacher create reusable **Lessons**, browse them in either a visual multi-column card grid or a compact list view, open a **Lesson** to edit its title inline and assign it to zero, one, or multiple **Themes** (many-to-many) with automatic debounced saving, and safely delete a **Lesson** after confirmation with its **Vault** folder moved to macOS Trash.

**Blocked by:** 02 (Theme management & sidebar navigation)

**Status:** ready-for-agent

- [ ] Clicking "+ New Lesson" creates a **Lesson** (pre-linked to the currently selected **Theme** when browsing a **Theme**, or unassigned when in **All Lessons** / **Unassigned**) and opens its detail view.
- [ ] The main content area renders **Lessons** for the active sidebar filter (**All Lessons**, **Unassigned** showing zero-**Theme** **Lessons**, or a specific **Theme**) in a tactile rounded multi-column card grid showing each **Lesson**'s placeholder cover area, title, and assigned **Theme** pills (with no user avatars or bookmark icons).
- [ ] A top-bar view toggle switches seamlessly between the visual card grid and a compact list view.
- [ ] Opening a **Lesson** displays its detail view where the user can edit the title inline and add or remove multiple **Themes** (M:N), persisting automatically after a short debounce without a Save button and showing subtle feedback on save errors.
- [ ] Deleting a **Theme** leaves **Lessons** that belonged only to that **Theme** intact and visible under **All Lessons** and **Unassigned**.
- [ ] Deleting a **Lesson** prompts for explicit confirmation, removes the **Lesson** record from SQLite, and moves its **Vault** asset directory (if present) to macOS Trash via the swappable `TrashAdapter`.
- [ ] Rust tests (`db` + `vault` with fake `TrashAdapter`) and Vitest + Testing Library tests (against in-memory `VaultAdapter`) cover **Lesson** CRUD, M:N **Theme** assignment, **Unassigned** filtering, grid/list toggling, debounced title auto-save, and confirmed deletion to Trash.
