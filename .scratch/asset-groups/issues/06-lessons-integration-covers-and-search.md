# 06: Live-Linked Asset Groups in Lessons, Covers & Lesson Search

**What to build:** Integrate **Asset Groups** end-to-end with **Lessons** as live-synced reusable units. Teachers can create a **Lesson** or add to an existing **Lesson** from mixed **Assets**-tab selections containing **Asset Groups**, link **Asset Groups** from inside a **Lesson** via **Link Existing Asset…** (cleanly deduplicating any pre-existing redundant individual member link in that **Lesson**), view linked **Asset Groups** collapsed by default inside **Lesson** detail with an inline expand chevron for member preview/open/reveal/**Set as Cover**, unlink whole groups cleanly, get automatic **Lesson** covers from visuals inside linked groups, jump to linked **Lessons** from the **Asset Group** Inspector's **Used in Lessons** list, and find **Lessons** by searching linked group or member names/notes.

**Blocked by:** 01 (Tracer Bullet — Create, Display & Inspect Asset Groups in the Assets Tab)

**Status:** resolved

- [x] Clicking **Create Lesson** or **Add to Existing Lesson…** in the **Assets** tab with a selection containing **Asset Groups** (alone or mixed with standalone **Assets**) links all selected groups and standalone **Assets** cleanly, inherits the active **Theme** (or shared **Themes**), copies the union of their **Tags**, and opens/updates the **Lesson**.
- [x] Inside a **Lesson**, **Link Existing Asset…** displays **Asset Groups** alongside standalone **Assets** (keeping grouped members tucked inside their group, searchable by member title/filename/notes, and marking already-linked groups).
- [x] Linking an **Asset Group** to a **Lesson** that already had one of its member **Assets** linked individually replaces that redundant individual link with the single **Asset Group** link cleanly without duplicating the file or losing an explicit **Lesson** cover pointing to that visual member.
- [x] Inside **Lesson** detail, each linked **Asset Group** renders collapsed by default (`▸ Title · N items`) with an inline chevron that expands its ordered member **Assets** underneath; expanding lets teachers preview a member, open it in its default app, reveal it in Finder, or click **Set as Cover** on a visual member, while **Unlink** acts on the whole **Asset Group** (leaving the group intact in the **Vault** and other **Lessons**).
- [x] Editing an **Asset Group** (adding, removing, reordering, or renaming members, or editing notes) immediately live-syncs in every **Lesson** linked to that group.
- [x] **Lesson** auto-cover resolution includes visual members inside linked **Asset Groups** (preferring each group's chosen cover before its first visual member), and unlinking a group whose member was the **Lesson** cover clears and falls back the cover automatically.
- [x] In the **Asset Group** Inspector, **Used in Lessons** lists every linked **Lesson** with clickable links that jump straight to that **Lesson**, and searching in the **Lessons** tab matches linked **Asset Group** titles, notes, and member titles/filenames/notes.
- [x] Verified with Rust domain tests (Lesson linking, deduplication, cover resolution/fallback, Lesson search) and full-app Vitest tests over the stdio bridge.

## Comments

- Resolved on integration branch `feat/asset-groups` (merge commit `8231425`; code review refinements in `6b4977b`).
