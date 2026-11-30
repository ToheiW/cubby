# 06: Freeform Tags with inline autocomplete & pill filtering

**What to build:** Give the teacher lightweight freeform **Tags** (such as *Songs/Tambourins* or *Craft*) independent of curriculum **Themes** — attachable inline on any **Lesson** with autocomplete and Enter-to-create, displayed as pills on **Lesson** cards and list rows, clickable to filter the current view, and automatically pruned when unused.

**Blocked by:** 03 (Lesson CRUD, visual grid/list views & M:N Theme assignment)

**Status:** resolved

- [x] Inside **Lesson** detail, an inline **Tag** input suggests existing **Tags** (case-insensitive matching) as the user types and creates and attaches a new **Tag** on Enter without creating case-variant duplicates.
- [x] The user can detach any **Tag** from a **Lesson** with one click; when a **Tag** is no longer attached to any **Lesson**, it is automatically pruned so unused **Tags** do not clutter autocomplete.
- [x] **Lesson** cards in grid view and rows in list view display their attached **Tag** pills distinctly from **Theme** badges.
- [x] Clicking a **Tag** pill filters the visible **Lessons** to those carrying that **Tag** (composed with the active **Theme** / **All Lessons** / **Unassigned** selection) and shows a clearable active **Tag** filter chip in the top area.
- [x] Rust tests (`db` + `vault`) cover M:N **Tag** attachment, case-insensitive deduplication, automatic orphan pruning, and **Tag**-filtered queries; Vitest + Testing Library tests cover autocomplete creation, removal, and click-to-filter flows through the in-memory `VaultAdapter`.

## Comments

- Resolved on integration branch `feat/lesson-vault-mvp` (merge commit `731fead`).
