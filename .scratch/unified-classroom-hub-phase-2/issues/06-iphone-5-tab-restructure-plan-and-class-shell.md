# 06: iPhone 5-Tab Restructure (`Plan` Folding `Timetable` + `Prep`)

**What to build:** Restructure the iPhone companion's root navigation into a clean 5-tab bar (**`Plan` · `Class` · `Gemini` · `Library` · `Calendar`**) by folding existing `TimetableTabView` and `PrepTabView` behind a top segmented control inside Tab 1 (**Plan**, launching on `Timetable`) and introducing the clean Tab 2 (**Class**: `Notes | Roster`, with no Class name in the header) ready for Phase 2 UniFFI wiring.

**Blocked by:** None (can start immediately; reconcile cleanly with any in-flight `PrepTabView` / `TimetableTabView` / `CubbyRootView` changes)

**Status:** resolved

- [ ] **5-tab shell update:** Update the root iPhone tab enum and shell to **`Plan`**, **`Class`**, **`Gemini`**, **`Library`**, and **`Calendar`**, keeping **`Plan`** as the default launch tab and preserving the persistent top-bar **Emerald Sync** pill, **Settings** trigger, Quick Look previews, Gemini global banner, and docked `AudioMiniPlayerBar`.
- [ ] **Folded `Plan` tab (`Timetable | Prep`):** Host a top segmented control inside **`Plan`** switching between **`Timetable`** (default on launch, preserving Now & Next, weekday readiness strip, Morning Props, and 1-tap audio/Quick Look) and **`Prep`** (preserving the full weekly `PrepTabView` checklist, day filter strip, `Hide ready`, and `Print Remaining`). Show the remaining **Prep Step** count inside the `Prep` segment label (e.g., `Prep · 4`) and preserve the remaining badge on the **`Plan`** tab.
- [ ] **Clean `Class` tab shell:** Provide the Tab 2 **`Class`** container with **no Class name in the navigation header** and a clean top segmented control switching between `Notes` and `Roster`, ready for ticket `07` to bind live `ClassStore` data.
- [x] **Verification:** Swift Testing unit tests and Simulator compilation pass cleanly via `scripts/verify-ios.sh --ios-sim`, confirming tab navigation, default launch on `Plan → Timetable`, segment switching to `Prep`, and badge count propagation.

## Comments

- Resolved on `feat/unified-classroom-hub-phase-2` (merged at `36706e9`; post-review hardening at `1774ed3`).
