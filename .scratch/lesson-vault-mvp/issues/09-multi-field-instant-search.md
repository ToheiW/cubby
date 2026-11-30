# 09: Multi-field instant search across the Vault

**What to build:** Add fast, instant search in the top bar that matches **Lesson** titles, Markdown aims/notes, **Props**, **Tags**, and **Asset** filenames — working cleanly alongside the active **Theme** (**All Lessons**, **Unassigned**, or a specific **Theme**) and active **Tag** filter so a teacher can locate any **Lesson** even if they only remember one prop or worksheet name.

**Blocked by:** 04 (TipTap WYSIWYG Markdown editor for Lesson aims & notes), 05 (Stateless Props list on Lessons), 06 (Freeform Tags with inline autocomplete & pill filtering), 07 (Copy-on-import Assets, duplicate renaming & post-import Trash toast)

**Status:** resolved

- [x] Typing in the top-bar search input filters the visible **Lessons** immediately across **Lesson** titles, `aims_markdown` contents, **Prop** labels, **Tag** names, and **Asset** filenames (case-insensitive, deduplicated per **Lesson**).
- [x] Search composes accurately with the active sidebar filter (**All Lessons**, **Unassigned**, or a specific **Theme**) and any active **Tag** pill filter.
- [x] When searching while scoped to a specific **Theme** or **Tag**, the UI clearly displays the active filter scope and offers a one-click action to broaden the same search to **All Lessons** (plus a clear button to reset search).
- [x] Empty search results display a helpful empty state distinguishing "no matches in this Theme" (with a one-click jump to **All Lessons**) from "no matches in the Vault".
- [x] Rust tests (`db` + `vault`) verify search matches across all five fields (title, aims/notes, **Props**, **Tags**, **Asset** filenames) and combined **Theme** + **Tag** filtering without duplicate rows; Vitest + Testing Library tests verify instant search updates, filter composition, and "Search All Lessons" behavior through the in-memory `VaultAdapter`.

## Comments

- Resolved on integration branch `feat/lesson-vault-mvp` (merge commit `cd343e8`).
