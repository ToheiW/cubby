# 04: Text-only Assets, optional Asset notes, Asset Inspector Drawer, and Vault deletion

**What to build:** Give teachers the ability to capture file-less physical games or activity ideas as **Text Assets**, attach optional Markdown notes/instructions to any file **Asset** (such as craft steps or age suitability), inspect and edit any **Asset** in a slide-over **Asset** Inspector drawer without losing grid scroll or filters, and safely delete an **Asset** permanently from the **Vault** with clear warnings when **Lessons** depend on it.

**Blocked by:** 02: Reusable Asset model, Vault migration, and Lessons | Assets Theme tab

**Status:** resolved

- [x] A **New Text Asset** button in both the **Assets** tab and **Lesson** detail opens a creation modal (title, Markdown notes/instructions, **Themes**, **Tags**) pre-populated with the active **Theme**/active **Tag** filters (or the open **Lesson**'s **Themes**), and cancelling/pressing Escape creates no empty placeholder record.
- [x] Text-only **Assets** render as readable note-preview cards (title + Markdown excerpt + **Theme**/**Tag** pills + linked **Lesson** count) in the **Assets** grid/list and appear cleanly inside **Lesson** detail; file **Assets** with non-empty notes display a subtle notes indicator badge.
- [x] Clicking any **Asset**—from either the **Assets** tab or inside a **Lesson**—opens a slide-over **Asset** Inspector drawer over the current view (preserving grid scroll and filters underneath).
- [x] The **Asset** Inspector supports: file preview (image, PDF, audio, or missing-file warning with *Open in Default App*, *Reveal in Finder*, original filename, and size) for file **Assets**; editable display **title** with autosave (preserving the real filename on disk); rich Markdown **notes** editor with autosave; **Theme** multi-select chips; shared **Tag** autocomplete picker; and a clickable **Used in Lessons** list that jumps straight to any linked **Lesson**.
- [x] Editing a shared **Asset**'s title, notes, **Themes**, or **Tags** updates live across the **Assets** tab, the Inspector, and any open **Lesson** linked to it.
- [x] Deleting an **Asset** from the **Assets** tab or **Asset** Inspector opens a confirmation dialog listing any **Lessons** currently using it; confirming moves its file (if any) to macOS Trash, cleans its empty asset folder, removes the **Asset** from the **Vault**, updates affected **Lessons** (including automatic cover fallback), and prunes any newly orphaned **Tags**.
- [x] Rust (`Vault` + `FakeTrashAdapter`) and frontend (`App` + `VaultStore` against `InMemoryVaultAdapter`) tests verify Text **Asset** creation, notes/title editing, live sync across **Lessons**, **Theme**/**Tag** updates, and Vault deletion with affected-**Lesson** warnings.

## Comments

- Resolved on integration branch `feat/standalone-reusable-assets` (merge commit `b314d34`, code-review fixes `79b8371`).
