# 02: Add, Import, Finder-Drop & Create Text Assets Inside an Asset Group

**What to build:** Give teachers every workflow for populating an existing **Asset Group** with both existing standalone **Assets** and newly created/imported files or text notes. From the **Assets** tab selection bar, teachers can select one or more standalone **Assets** and click **Add to Group…** to file them into an existing **Asset Group** via a searchable picker. Inside the **Asset Group** Inspector, teachers can click **Add Existing Assets…** to pull in standalone **Assets**, click **Add Files | ▾** (supporting both default Copy and **⌘** Move to macOS Trash) to import files directly into the group, click **New Text Asset** to add a text note directly inside the group, or drag files from Finder onto the window while the **Asset Group** Inspector is open so they import straight into that group.

**Blocked by:** 01 (Tracer Bullet — Create, Display & Inspect Asset Groups in the Assets Tab)

**Status:** resolved

- [x] Selecting 1+ standalone **Assets** in the **Assets** tab enables **Add to Group…** in the floating selection bar, opening a searchable picker of existing **Asset Groups**; picking a group moves the selected **Assets** into it (clearing member-level **Themes**/**Tags** and rejecting any **Asset** already in another group) and updates the top-level view immediately.
- [x] Inside the **Asset Group** Inspector, **Add Existing Assets…** opens a searchable picker of standalone (ungrouped) **Assets** and adds selected **Assets** to the end of the group's member list.
- [x] Inside the **Asset Group** Inspector, the split **Add Files | ▾** button imports chosen files directly into the open **Asset Group** (at their standard asset-scoped disk paths per ADR-0003), supporting both default Copy (with opt-in trash toast) and **⌘** Move (verify-then-trash originals via the trash adapter).
- [x] Inside the **Asset Group** Inspector, **New Text Asset** opens the text-asset creation dialog and creates the new text-only **Asset** directly inside that **Asset Group** (canceling leaves no empty placeholder record).
- [x] While the **Asset Group** Inspector is open, dragging files from Finder over the window pauses the background canvas drop listener, displays the drop overlay targeting the open **Asset Group** by title (flipping live between Copy and **⌘** Move when **⌘** is held), and imports dropped files directly into that group.
- [x] Pre-existing individual **Lesson** links on a standalone **Asset** added to an **Asset Group** are left untouched rather than silently mutating older **Lessons**.
- [x] Verified with Rust domain tests (exclusive membership enforcement, import-into-group Copy and Move via fake trash adapter) and full-app Vitest tests including synthetic Finder drop events over the desktop shell seam.

## Comments

- Resolved on integration branch `feat/asset-groups` (merge commit `886baea`; code review refinements in `6b4977b`).
