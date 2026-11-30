# 05: Assets filter bar (Multi-Tag AND, Kind, Unused) and expanded Search

**What to build:** Make browsing a **Theme** like *Christmas* for inspiration fast and tactile by adding a compact filter bar in the **Assets** tab (clickable **Tag** pills with **AND** matching, **Asset** kind pills, and an **Unused** toggle) alongside instant search across **Asset** titles, filenames, notes, and **Tags**, while also expanding **Lessons** tab search to match linked **Asset** display titles and notes.

**Blocked by:** 02: Reusable Asset model, Vault migration, and Lessons | Assets Theme tab

**Status:** resolved

- [x] The **Assets** tab renders a filter bar displaying clickable **Tag** pills for all **Tags** used by **Assets** in the current scope (**All**, **Unassigned**, or the active **Theme**), keeping those scope **Tag** pills visible even while one or more **Tag** filters are active so switching between `#worksheet`, `#game`, and `#craft` takes one click.
- [x] Selecting multiple **Tag** pills filters **Assets** using **AND** semantics (matching **Assets** carrying every selected **Tag**).
- [x] The filter bar includes an **Asset** kind selector (*All*, *PDF*, *Image*, *Audio*, *Text*, *Other*), an **Unused** toggle showing only **Assets** linked to zero **Lessons**, and a one-click clear-filters action when filters are active.
- [x] The top search bar filters **Assets** instantaneously across display **title**, original **filename**, Markdown **notes**, and attached **Tag** names within the active scope, showing a scope banner with a quick **Search All Assets** action when narrowed by **Theme** or filters.
- [x] Searching in the **Lessons** tab matches linked **Asset** display titles and Markdown notes in addition to **Lesson** titles, aims/notes, **Props**, **Lesson** **Tags**, and **Asset** filenames.
- [x] Rust database tests and frontend `App` / `VaultStore` tests verify **AND** multi-tag composition, scope-retained **Tag** pills, kind and **Unused** filtering, escaped `LIKE` search across all fields, and expanded **Lesson** search.

## Comments

- Resolved on integration branch `feat/standalone-reusable-assets` (merge commit `f6e10d7`).
