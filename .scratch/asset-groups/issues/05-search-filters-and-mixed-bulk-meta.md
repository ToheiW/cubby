# 05: Search, Groups/Kind/Unused Filters & Mixed Multi-Select Bulk Metadata

**What to build:** Make **Asset Groups** and all files tucked inside them fully discoverable and batch-manageable through the **Assets** tab's search bar, filter bar, and persistent multi-select bar. Search matches both **Asset Group** metadata and member **Asset** fields (showing a subtle match hint when a search hits inside a group), the kind filter adds a **Groups** pill while specific kind filters still match groups containing that kind, scoped **Tag** pills and **Unused** filtering treat groups accurately, and persistent multi-select supports selecting **Asset Groups** alongside standalone **Assets** for bulk **Add Tags / Themes** while enforcing the flat 1-level rule on grouping buttons.

**Blocked by:** 01 (Tracer Bullet — Create, Display & Inspect Asset Groups in the Assets Tab)

**Status:** resolved

- [x] Searching in the **Assets** tab matches **Asset Group** titles, notes, and **Tags** as well as member **Asset** titles, filenames, and notes; when a search matches via a member rather than the group's own title/notes/tags, the group card and list row display a subtle match hint (such as `Matches: hat.pdf`).
- [x] The kind filter bar includes a **Groups** pill (*All | Groups | PDF | Image | Audio | Text | Other*); selecting **Groups** shows only **Asset Groups**, while selecting a specific kind such as **PDF** or **Image** shows both standalone **Assets** of that kind and any **Asset Group** containing at least one member of that kind.
- [x] Scoped **Tag** pills in the **Assets** filter bar include **Tags** used by both standalone **Assets** and **Asset Groups** in the current **Theme** scope, with **AND** matching across multiple selected **Tags**.
- [x] Toggling the **Unused** filter shows an **Asset Group** only when neither the group nor any of its member **Assets** is linked to any **Lesson**.
- [x] Persistent multi-select checkboxes across filter changes support selecting **Asset Groups** alongside standalone **Assets**: the selection bar shows an accurate combined count, **Add Tags / Themes** applies atomically to all selected standalone **Assets** and **Asset Groups**, and **Group** / **Add to Group…** are hidden or disabled whenever any **Asset Group** is part of the selection.
- [x] Verified with Rust query/filter/bulk-metadata tests and full-app Vitest tests exercising search hints, all filter combinations, and mixed persistent multi-select across filter changes.

## Comments

- Resolved on integration branch `feat/asset-groups` (merge commit `e95e9d2`; code review refinements in `6b4977b`).
