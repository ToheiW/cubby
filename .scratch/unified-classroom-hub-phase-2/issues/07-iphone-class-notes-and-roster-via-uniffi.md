# 07: iPhone `Class` (`Notes` & `Roster`) via `cubby-ffi` UniFFI

**What to build:** Wire Phase 1's Roster, FieldNotes, and pure-Rust quick-capture parser through `cubby-ffi` UniFFI (`CubbyCore.xcframework`) into the iPhone **`Class`** tab—prioritizing instant **Coverage Radar** visibility and effortless one-handed / voice-dictated capture in `Class → Notes`, alongside a calm read-only **Student Detail** timeline and **Monthly Reports** viewer in `Class → Roster`.

**Blocked by:** 06: iPhone 5-Tab Restructure (`Plan` Folding `Timetable` + `Prep`)

**Status:** resolved

- [ ] **UniFFI Classroom exports & `CubbyCore.xcframework` rebuild:** Export coarse async Classroom read models, mutations, and Phase 1's pure-Rust `@Student`/`#domain` parser + autocomplete helpers through `crates/cubby-ffi` (executed off `MainActor` via `spawn_blocking`) and wrap them in `CubbyClient` + `ClassStore`.
- [ ] **Silent active-Class loading & quiet multi-class fallback:** Automatically load the single active **Class** with **no Class name displayed in headers**. Show a gentle setup/pair prompt if a fresh unpaired iPhone has zero **Classes** (with minimal first-run creation), and surface a `Switch Class` item inside `Roster`'s `⋯` toolbar menu *only* when more than one active **Class** exists.
- [ ] **`Class → Notes` (Radar-first & fast one-handed capture):**
  - Top horizontal **Coverage Radar** strip using the same open reporting window as Mac (under-target **Students** surfaced first); tapping a child's chip opens/focuses quick capture prefilled with `@Name `.
  - Fast quick-capture composer backed by the Rust parser with above-keyboard tappable `@Student` & `#domain` quick-insert chips, inline disambiguation pills for ambiguous `@` mentions, `Quote` / `Milestone` / `Star` toggles, and a 1-tap **`Unsorted`** mode toggle for quick voice-dictated brain-dumps.
  - Compact amber **Unsorted Notes** banner (when > 0) plus a subtle **`Class`** tab badge; tapping the banner opens a queue sheet to **Promote** a note into an **Observation** or **Dismiss** it (with a clean hook point for ticket `08`'s Gemini handoff).
  - Day-grouped recent **Daily Log** feed supporting tap-to-edit and confirmed delete.
- [ ] **`Class → Roster` & Student Detail:** Read-only active roster list (rendering synced local student avatar photos when present, falling back to color initial swatches). Tapping a child opens **Student Detail** with `All | Quotes | Milestones` observation filtering, a `+ Log Note` button prefilled with `@Name `, and read-only **Monthly Reports** with Copy/Share—keeping roster, domain, and section administration on MacBook.
- [ ] **Sync-triggered refresh:** Refresh `ClassStore` automatically after `SyncStore` completes a LAN sync pass so Mac edits, new **Unsorted Notes**, and student avatars appear immediately.
- [x] **Verification:** Rebuild `CubbyCore.xcframework` and verify with `scripts/verify-ios.sh --rebuild-xcframework --ios-sim`, adding parallel Swift Testing suites backed by real local `CubbyCore.xcframework` vaults covering Coverage Radar ordering, Rust-backed quick capture/disambiguation, Unsorted Notes promote/dismiss, and Student Detail read models.

## Comments

- Resolved on `feat/unified-classroom-hub-phase-2` (merged at `745bae8`; post-review hardening at `1774ed3`).
