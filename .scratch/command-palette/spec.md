# Global Command Palette & Keyboard Navigation — Specification

Status: ready-for-agent

## Problem Statement

As a teacher's **Vault** grows across school years with hundreds of **Lessons**, **Assets**, **Asset Groups**, **Themes**, **Tags**, **Calendar Events**, **Todos**, **Inbox** items, and **Timetable Weeks**, jumping between sections or finding a specific material takes too many clicks. Today, searching in **Cubby** is scoped to whichever view and filter is currently open (the top bar searches only the active library tab and scope, **Calendar** searches only **Calendar** items, and **Inbox** searches only **Inbox** items), and common actions like switching views, opening **Prep Checklist**, batch printing today's **Slots**, creating a **Lesson** or **Todo**, or opening Settings require hunting through sidebars, headers, and menus. Moreover, existing keyboard shortcuts are scattered across individual views with no single place to discover them, and keyboard-first teachers have no fast home-row navigation across **Cubby**.

## Solution

Introduce a zero-dependency, hand-rolled Svelte 5 **Command Palette** and unified keyboard navigation layer inside **Cubby**, following `GLOSSARY.md` and `ADR-0014`:

- **Strict VS Code Two-Mode Split**:
  - **Search Mode (`⌘K` or `/`, plus a subtle clickable `⌘K` trigger button in the sidebar):** Strictly searches across the entire active **Vault** (never mixing commands into item results) through a dedicated Rust `VaultQuery` powered by `nucleo-matcher`.
  - **Command Mode (`⌘⇧P`, `:`, or typing `>` at the start of the input):** Strictly filters and runs non-destructive **Cubby** actions via `fuzzysort`. Typing `>` switches from Search Mode into Command Mode; deleting `>` returns smoothly to Search Mode.
- **Full-Vault Fuzzy Search in Rust (`nucleo-matcher`)**:
  - Single dedicated Rust query searching **Lessons** (title, aims, **Props**, **Tags**, **Themes**), **Assets** (title, filename, notes, **Tags**, **Themes**, kind), **Asset Groups** (title, notes, member titles/filenames, **Tags**, **Themes**), **Themes**, **Tags**, **Calendar Events** (title, notes), **Todos** (title, notes — open **Todos** ranked strictly ahead of completed ones), **Inbox** items (filename, subfolder), and **Timetable Weeks** (week notes, ISO dates, month/year names, and smart relative jumps such as *"this week"*, *"next week"*, *"last week"*).
  - Supports space-separated multi-token AND matching, Unicode/CJK-safe fuzzy scoring, title-first ranking (exact title → title prefix → title fuzzy/substring score → secondary-field match, tie-broken by recency), per-section caps (~5 items per result section), matched character indices for inline highlighting, and compact secondary match hints (such as `Prop: tambourine` or `Contains: hat.pdf`).
- **Single Shared Command & Shortcut Registry (`fuzzysort`)**:
  - One TypeScript registry defines every **Command Mode** action, its group (*Context*, *Navigate*, *Create & Import*, *Weekly Prep & Printing*, *Settings & Vault*), curated search aliases (for example, `zip` matching *Export Week Bundle*), visibility predicate (context-aware commands appear only when relevant and boost to the top), right-aligned macOS and Vim keycap badges, and non-destructive executor.
  - The same registry drives global keyboard shortcut dispatch (`⌘1`–`⌘5` matching top-to-bottom sidebar order, `⌘N`, `⌘⇧N`, `⌘⇧I`, `⌘⇧T`, `⌘P`, `⌘⇧B`, `⌘,`) and surfaces existing view-local shortcuts (`⌘L`, `⌘E`, `P`, `T`, `[`/`]`, `Space`) as discoverable badges in Command Mode so bindings and UI labels can never drift.
- **Non-Disruptive Selection & Session Recents**:
  - Selecting an **Asset** or **Asset Group** opens its inspector drawer right over the current view without navigating away from **Timetable** or **Calendar**; selecting a **Lesson**, **Theme**, **Tag**, **Calendar Event**, **Todo**, **Inbox** item, or **Timetable Week** jumps cleanly to the right destination and opens its detail/inspector where applicable. Pressing `⌘Enter` on a highlighted file **Asset** triggers native macOS Quick Look immediately.
  - Opening Search Mode before typing shows session-only in-memory **Recently Opened** items (up to 8 per **Vault**, cleared on **Vault** switch, zero SQLite schema changes), backed by **Recently Updated** **Lessons** and **Assets** from `vault.db` when the session list is empty. Opening Command Mode before typing shows context-aware commands first followed by the full grouped catalog.
- **Tier 2 Vim-Style Navigation & Strict Focus Guarding**:
  - Inside the palette: `⌃J` / `⌃N` (down) and `⌃K` / `⌃P` (up) alongside `↓` / `↑`, plus `Home` / `End`, `Enter`, `⌘Enter`, and `Escape`.
  - Global & view-local Vim bindings: `/` (Search Mode), `:` (Command Mode), two-key `g`-chords (`g i` **Inbox**, `g t` **Timetable**, `g c` **Calendar**, `g a` All, `g n` No Theme) with an 800ms timeout and subtle bottom-corner `g …` indicator, `h` / `l` for prev/next week in **Timetable** and prev/next month in **Calendar**, and `j` / `k` in the **Inbox** queue.
  - Strict focus guarding: all global shortcuts pause when any blocking modal dialog is open; `⌘K` and `⌘⇧P` remain available from inspector drawers and `NotesEditor` (flushing pending debounced edits cleanly); single-key and Vim shortcuts pause inside text inputs and `NotesEditor`.

## User Stories

### Summoning & Mode Switching

1. As a teacher working anywhere in **Cubby**, I want to press `⌘K` (or `Ctrl+K` fallback) to open the Command Palette directly in Search Mode, so that I can find any item in my **Vault** without taking my hands off the keyboard.
2. As a teacher who prefers using the mouse or hasn't memorized shortcuts yet, I want a subtle clickable `⌘K` search button in the sidebar, so that the Command Palette is immediately discoverable and clickable.
3. As a teacher wanting to run an action rather than find an item, I want to press `⌘⇧P` to open the Command Palette directly in Command Mode (pre-filled with `>`), so that I can run commands immediately.
4. As a teacher already inside Search Mode, I want typing `>` as the first character to switch smoothly into Command Mode—and backspacing past `>` to return to Search Mode—so that I never have to close and reopen the palette to switch intent.
5. As a teacher using Search Mode, I want commands strictly excluded from Search Mode results (and **Vault** items strictly excluded from Command Mode results), so that searching for a **Lesson** named *"Calendar Song"* never collides with the *"Go to Calendar"* command.
6. As a teacher closing the Command Palette with `Escape` or by clicking the backdrop, I want focus to return cleanly to the element I was using before opening the palette, so that I don't lose my place.

### Full-Vault Fuzzy Search (Search Mode)

7. As a teacher searching from **Timetable** or **Calendar**, I want Search Mode to query the entire active **Vault** rather than only the active tab's filtered slice, so that I can find any **Lesson**, **Asset**, **Asset Group**, **Theme**, **Tag**, **Calendar Event**, **Todo**, **Inbox** file, or **Timetable Week** from anywhere.
8. As a teacher typing quickly, I want VS Code/fzf-style fuzzy abbreviation matching (such as `"snfl"` matching *"Senses Flashcards"*), so that I can reach familiar materials in three or four keystrokes.
9. As a teacher combining terms, I want space-separated multi-token AND matching (such as `"senses pdf"` matching a PDF **Asset** in *"The Senses"*), so that I can narrow results naturally across titles, kinds, **Themes**, and **Tags**.
10. As a bilingual teacher with English and Chinese materials, I want fuzzy and multi-token search to work seamlessly across CJK and mixed-script titles, filenames, notes, **Props**, **Themes**, and **Tags**, so that searching `"天气"` finds my weather materials accurately.
11. As a teacher who remembers a physical classroom item rather than a **Lesson** title, I want searching `"tambourine"` to surface the matching **Lesson** with a compact `Prop: tambourine` match hint, so that I know why it matched.
12. As a teacher searching for a worksheet tucked inside an **Asset Group**, I want searching its member filename or title to surface the **Asset Group** with a compact `Contains: <filename/title>` match hint, so that I can locate multi-part crafts quickly.
13. As a teacher looking at search results, I want matched characters highlighted inline on each result's title and results ranked title-first (exact title → prefix → fuzzy title → secondary field), so that the best match is visually obvious and usually highlighted first for immediate `Enter`.
14. As a teacher searching a common word like *"winter"*, I want results grouped by entity section and capped per section (default 5 per section), so that twenty matching **Assets** don't bury matching **Lessons**, **Themes**, or **Calendar Events**.
15. As a teacher searching **Todos**, I want open **Todos** ranked strictly ahead of completed **Todos** while completed **Todos** remain findable when I explicitly search for them, so that active reminders take priority without hiding finished history.
16. As a teacher jumping to a specific week in **Timetable**, I want Search Mode to match relative phrases (*"this week"*, *"next week"*, *"last week"*), ISO dates/months (*"2026-10"*, *"Oct 2025"*), and materialized **Timetable Week** notes, so that I can jump straight to any week by typing.
17. As a teacher switching between **Vaults**, I want Search Mode to always query only the currently open **Vault** and drop stale in-flight search responses if I type faster than queries resolve or switch **Vaults**, so that results never flicker or leak across **Vaults**.

### Result Selection & Quick Look

18. As a teacher planning on **Timetable** or **Calendar**, I want pressing `Enter` on an **Asset** or **Asset Group** search result to open its existing inspector drawer right over my current view without navigating me away, so that I can check notes, print settings, or previews without losing my weekly grid.
19. As a teacher opening a **Lesson** from Search Mode, I want pressing `Enter` to open that **Lesson**'s detail view directly, so that I can review aims, **Props**, and linked **Assets** immediately.
20. As a teacher opening a **Theme** or **Tag** from Search Mode, I want pressing `Enter` to navigate to the **Vault** library scoped to that **Theme** or filtered by that **Tag**, so that I can browse its contents right away.
21. As a teacher opening a **Calendar Event** or **Todo** from Search Mode, I want pressing `Enter` to switch to **Calendar** and open the corresponding event or **Todo** inspector drawer, so that I can view or edit it in one step.
22. As a teacher opening an **Inbox** item from Search Mode, I want pressing `Enter` to switch to **Inbox** and select that item for triage, so that I can file it immediately.
23. As a teacher opening a **Timetable Week** from Search Mode, I want pressing `Enter` to switch to **Timetable** focused on that week, so that I can inspect or plan it immediately.
24. As a teacher wanting to preview a PDF, Office document, or image without even opening the inspector drawer, I want pressing `⌘Enter` on a highlighted file **Asset** in Search Mode to invoke native macOS Quick Look directly, so that visual confirmation takes one keystroke.

### Empty State & Session Recents

25. As a teacher bouncing back and forth between two **Lessons** or **Assets** during Sunday prep, I want opening Search Mode (`⌘K`) before typing to display up to 8 **Recently Opened** items from this session (most recent first), so that switching back takes `⌘K` → `↵`.
26. As a teacher opening Search Mode right after launching **Cubby** (before opening anything in the session), I want the empty state to fall back to **Recently Updated** **Lessons** and **Assets** from the **Vault**, so that the palette is immediately useful on first open.
27. As a teacher switching **Vaults**, I want session **Recently Opened** items cleared automatically and kept strictly in memory (with no database migration), so that recents never leak between **Vaults** or clutter `vault.db`.
28. As a teacher using the palette, I want a quiet footer legend showing the key hints (`> commands · ⌃J/⌃K move · ↵ open · ⌘↵ Quick Look`), so that navigation and mode-switching stay effortless to recall.

### Command Mode (`>`) & Discoverable Global Shortcuts

29. As a teacher in Command Mode (`>`), I want fuzzy abbreviation filtering across command titles, groups, and curated aliases (such as `> zip` finding *Export Week Bundle* or `> prep` finding *Open Prep Checklist*) with matched characters highlighted inline, so that I don't need to remember exact command wording.
30. As a teacher opening Command Mode before typing, I want currently applicable context-aware commands (such as *Print Lesson* inside a **Lesson**, *Quick Look* / *Reveal in Finder* while inspecting an **Asset**, or *Toggle Library Drawer* on **Timetable**) boosted to the top ahead of the grouped catalog, so that the likeliest action is one keystroke away.
31. As a teacher learning **Cubby**'s shortcuts over time, I want every keybound command in Command Mode to show its right-aligned macOS and Vim keycap badges (including existing view shortcuts like `⌘L`, `⌘E`, `P`, `T`, `[`/`]`, `Space`), sourced from one central registry, so that Command Mode doubles as an always-accurate shortcut cheatsheet.
32. As a teacher jumping between top-level views, I want `⌘1` (**Inbox**), `⌘2` (**Timetable**), `⌘3` (**Calendar**), `⌘4` (All), and `⌘5` (No Theme) to mirror the exact top-to-bottom order of the sidebar, so that workspace switching becomes muscle memory.
33. As a teacher creating or importing materials, I want `⌘N` (New **Lesson**), `⌘⇧N` (New Text **Asset**), `⌘⇧I` (Import Files to **Vault**, avoiding Tiptap's `⌘I` italic), `⌘⇧T` (New **Todo**), `⌘⇧B` (Toggle **Bundle** Drawer, avoiding Tiptap's `⌘B` bold), and `⌘,` (Open Settings) to work consistently across views.
34. As a teacher printing frequently, I want `⌘P` to invoke **Cubby**'s real batch printer context-awarely (printing the active **Lesson**, inspected **Asset** / **Asset Group**, or Today's **Timetable** **Slots**) instead of an unusable webview print dialog.
35. As a teacher protecting years of teaching materials, I want Command Mode to remain strictly non-destructive (omitting delete/trash commands), so that an accidental `Enter` in the palette can never delete a **Lesson**, **Asset**, **Theme**, or **Calendar Event**.

### Tier 2 Vim Navigation & Focus Guarding

36. As a teacher who uses Vim bindings, I want `⌃J` / `⌃N` (down) and `⌃K` / `⌃P` (up) inside the Command Palette alongside `↓` / `↑`, so that I can move through results without leaving home row while typing.
37. As a teacher outside text inputs, I want `/` to open Search Mode and `:` to open Command Mode (`>`), so that Vim-style summon keys work seamlessly alongside `⌘K` and `⌘⇧P`.
38. As a teacher using Vim workspace chords, I want `g` followed within 800ms by `i` (**Inbox**), `t` (**Timetable**), `c` (**Calendar**), `a` (All), or `n` (No Theme) to jump directly to those views, with a subtle bottom-corner `g …` indicator while armed and immediate cancellation via `Escape`, timeout, or any unrelated key.
39. As a teacher navigating dates and queues, I want `h` / `l` to step to previous/next week in **Timetable** and previous/next month in **Calendar** (alongside `[` / `]`), and `j` / `k` to step through the **Inbox** queue (alongside `↓` / `↑`), whenever no text input is focused.
40. As a teacher working inside a blocking modal (such as Settings, Print Batch, Schedule Template, Theme modal, New Text Asset modal, or a delete confirmation dialog), I want all global shortcuts—including `⌘K`, `⌘⇧P`, `/`, `:`, `g`-chords, and `⌘1`–`⌘5`—suppressed, so that the Command Palette never stacks on top of unsaved modal forms or destructive confirmations.
41. As a teacher writing notes in `NotesEditor` or editing an input inside an inspector drawer, I want single-key and Vim shortcuts (`/`, `:`, `g`-chords, `h`/`l`/`j`/`k`) suppressed so I can type freely, while `⌘K` and `⌘⇧P` remain available (flushing pending debounced note edits before navigating away).
42. As a teacher typing Chinese/CJK with an Input Method Editor (IME), I want the Command Palette to ignore `Enter` and `Escape` while IME composition is active (`isComposing`), so that confirming a CJK candidate never accidentally launches a command or closes the palette.
43. As a teacher navigating palette results with the keyboard, I want stationary mouse pointer position never to hijack keyboard selection (only deliberate pointer movement updates hover selection), and active rows to scroll smoothly into view (`scrollIntoView`), so that keyboard navigation feels rock-solid.

## Implementation Decisions

### 1. Rust Global Fuzzy Search Module (`nucleo-matcher`)

Add `nucleo-matcher` (`0.3.1`) to the Rust backend crate and encapsulate all global Command Palette search logic in a dedicated **Vault** domain submodule (keeping the top-level **Vault** module focused on lifecycle, exports, and shared types, and keeping the session layer as a thin dispatch seam per repo conventions and `ADR-0004`):

- **IPC Contract (`VaultQuery::SearchCommandPalette` / `VaultQueryReply::SearchCommandPalette`)**:
  - Exposed through the existing narrow typed `tauri-specta` IPC gateway and stdio session bridge so frontend tests run directly against real Rust SQLite + `nucleo-matcher`.
  - Input shape: `{ query: string, limitPerGroup?: number, today?: string }` (default `limitPerGroup` = 5; optional `today` ISO date override for deterministic tests of relative **Timetable Week** jumps).
  - Output shape: grouped result sections (`lessons`, `assets`, `assetGroups`, `themes`, `tags`, `calendarEvents`, `todos`, `inboxItems`, `timetableWeeks`) plus an `isEmptyQuery: boolean` flag. Every item carries its display title, minimal metadata needed for row rendering and navigation, `titleMatchIndices: number[]` (Unicode scalar / JS character indices so CJK and emoji highlighting aligns cleanly), and optional `matchHint: string | null`.
- **Empty-Query Mode**:
  - When `query.trim()` is empty, return the most recently updated **Lessons** and **Assets** (ordered by `updated_at DESC`, capped at `limitPerGroup`) with empty `titleMatchIndices`, supplying the fallback for the empty Search Mode state when the frontend session recents list is empty.
- **Non-Empty Multi-Token Fuzzy Scoring**:
  - Parse queries into space-separated tokens evaluated with AND semantics using `nucleo-matcher` (smart-case, Unicode/CJK normalization, word-boundary bonuses).
  - Score each candidate against its primary title first (recording character match indices when all tokens match the title) and against its secondary searchable fields (aims, **Props**, filenames, notes, **Tags**, **Themes**, **Asset Group** members, asset kind name, linked event title, subfolder, or **Timetable Week** date/month/note).
  - Rank candidates within each section deterministically: exact case-insensitive title match → title prefix match → `nucleo-matcher` title score → secondary-field match score, tie-broken by recency (`updated_at DESC`, or open-before-completed then due date / `updated_at DESC` for **Todos**, and chronological relevance for **Calendar Events** / **Timetable Weeks**).
  - Generate concise `matchHint` strings only when the match relied on a secondary field not visible in the primary title (for example, `Prop: tambourine`, `Contains: hat.pdf`, `Tag: Craft`, `Theme: The Senses`, `Notes`, `Filename: …`).
  - Include smart relative **Timetable Week** entries when the query matches *"this week"*, *"next week"*, *"last week"*, or *"today"* (deduplicated by `weekStartDate` against matching materialized weeks).
  - Cap each section at `limitPerGroup` (default 5).
- **Zero SQLite Schema Changes**:
  - Global search reads existing **Vault** tables and the existing live filesystem **Inbox** scanner with no new migrations required.

### 2. Single Shared Frontend Command & Shortcut Registry (`fuzzysort`)

Add `fuzzysort` to the frontend dependencies and create a dedicated frontend commands module acting as the sole source of truth for Command Mode (`>`) and global keyboard dispatch (`ADR-0014`):

- **Command Registry**:
  - Each command record declares: `id`, `title`, `group` (*Context*, *Navigate*, *Create & Import*, *Weekly Prep & Printing*, *Settings & Vault*), `aliases: string[]`, optional `shortcut` (canonical keycap display such as `⌘2` + matcher spec), optional `vimChord` / `vimKey` display (such as `g t`, `h` / `l`, `j` / `k`), optional `isVisible(ctx)` predicate, optional `isContextBoosted(ctx)` predicate, `disabledReason(ctx)` (for example when no exportable items exist on the current week), and `execute(ctx)`.
  - Strictly non-destructive: no delete, clear-completed, or trash operations are registered.
  - Full v1 catalog covers:
    - **Navigate**: Go to **Timetable** (This Week / Next Week / Previous Week), Go to **Calendar** (Month / Upcoming), Go to **Inbox** (with live untriaged count badge), Go to All **Assets** / All **Lessons** / No Theme.
    - **Create & Import**: New **Lesson** (`⌘N`), New Text **Asset** (`⌘⇧N`), Import Files to **Vault** (`⌘⇧I`), Add Files to **Inbox**, New **Theme**, New **Todo** (`⌘⇧T`), New **Calendar Event**.
    - **Weekly Prep, Printing & Bundles**: Print Today's **Slots** (and context-aware `⌘P`), Print This **Timetable Week**, Open **Prep Checklist** (`P` on **Timetable**), Export Week **Bundle** (`⌘E` on **Timetable**), Toggle **Bundle** Drawer (`⌘⇧B`), Edit **Schedule Template**.
    - **Context-Aware** *(visible only when applicable, boosted to top)*: inside a **Lesson** (*Print Lesson*, *Add Lesson to Bundle*, *Back to Library*); inspecting an **Asset** / **Asset Group** (*Print*, *Quick Look* `Space`, *Reveal in Finder*); on **Timetable** (*Toggle Library Drawer* `⌘L`, *This Week* `T`, *Previous/Next Week* `[`/`]` / `h`/`l`); on **Calendar** (*Today* `T`, *Previous/Next Month* `[`/`]` / `h`/`l`).
    - **Settings & Vault**: Settings: **Print Profiles** (`⌘,`), Settings: Printers, Switch **Vault**, Create New **Vault**, Toggle Grid / List View (when in Library).
- **Command Matcher (`fuzzysort`)**:
  - Matches query text after `>` against command title, group, and curated aliases via `fuzzysort`, returning ranked matches with character highlight indices for the command title and keeping context-boosted commands ahead on tie/empty query.
- **Global Shortcut & `g`-Chord Router**:
  - Reads keybindings directly from the command registry so global keydown handling and Command Mode keycap pills can never drift.
  - Handles `⌘K`/`Ctrl+K` (Search Mode), `⌘⇧P`/`Ctrl+Shift+P` (Command Mode), `⌘1`–`⌘5` (matching sidebar order: **Inbox**, **Timetable**, **Calendar**, All, No Theme), `⌘N`, `⌘⇧N`, `⌘⇧I`, `⌘⇧T`, `⌘P`, `⌘⇧B`, `⌘,`, plus Tier 2 Vim triggers `/` (Search Mode), `:` (Command Mode), and two-key `g`-chords (`g i`, `g t`, `g c`, `g a`, `g n`) with an 800ms timer and reactive `pendingChord` state driving the subtle bottom-corner `g …` indicator.
  - **Focus Guarding**:
    - Blocking modal guard: checks active modal state (and `[role="dialog"][aria-modal="true"]` excluding the Command Palette itself) and suppresses **all** global shortcuts while a blocking modal is open.
    - Text-input guard: suppresses single-key and Vim shortcuts (`/`, `:`, `g`-chords, `h`/`l`/`j`/`k`) when focus is in `INPUT`, `TEXTAREA`, `SELECT`, or `contentEditable` (`NotesEditor`), while allowing `⌘K` and `⌘⇧P` (triggering blur/flush cleanly when executing a navigation).
    - Inspector drawers (`AssetInspectorDrawer`, `AssetGroupInspectorDrawer`, `TimetablePrepDrawer`, Calendar drawers) do **not** block `⌘K` / `⌘⇧P` or context-aware commands.
- **Tier 2 View-Local Vim Aliases**:
  - **Timetable**: add `h` / `l` alongside existing `[` / `]` for previous/next week (respecting text inputs and modals).
  - **Calendar**: add `h` / `l` alongside existing `[` / `]` for previous/next month (respecting text inputs and modals).
  - **Inbox**: add `j` / `k` alongside existing `ArrowDown` / `ArrowUp` in the queue (respecting text inputs and modals).

### 3. Hand-Rolled Svelte 5 Command Palette UI & Navigation Wiring

Build the Command Palette directly in Svelte 5 runes + Tailwind CSS v4 on top of Cubby's existing stacked `focusTrap` action (`ADR-0014`):

- **Accessibility & Keyboard Mechanics**:
  - Combobox/listbox ARIA contract (`role="dialog"`, `aria-modal="true"`, input with `role="combobox"`, `aria-expanded="true"`, `aria-controls`, `aria-activedescendant`, list with `role="listbox"`, sections with `role="group"`, rows with `role="option"` and `aria-selected`).
  - Full keyboard support: `ArrowDown` / `⌃J` / `⌃N`, `ArrowUp` / `⌃K` / `⌃P`, `Home` / `End`, `Enter` (execute primary action), `⌘Enter` (native macOS Quick Look on highlighted file **Asset** in Search Mode), `Escape` (close and restore focus via `focusTrap`).
  - IME safety: ignore `Enter` and `Escape` when `event.isComposing` is true.
  - Pointer hygiene: track pointer movement so a stationary cursor under the list never steals keyboard-driven active selection; keep active row visible via `scrollIntoView({ block: 'nearest' })`.
- **Async Search Freshness**:
  - Guard Search Mode IPC calls with a monotonic request counter + active **Vault** generation check (matching `ADR-0005` patterns) and light debounce (~60–80ms) so rapid typing or **Vault** switches never render stale results.
- **Session-Only Recents Store**:
  - Maintain an in-memory per-**Vault** MRU list (max 8 items, deduplicated by `(kind, id)`) updated whenever a user opens a **Lesson**, **Asset**, **Asset Group**, **Theme**, **Tag**, **Calendar Event**, **Todo**, or **Timetable Week** from the palette (or normal navigation where convenient), automatically reset when `activeVault.path` changes.
- **In-Place & Cross-View Navigation Wiring**:
  - **Asset** / **Asset Group** → open `AssetInspectorDrawer` / `AssetGroupInspectorDrawer` right over the active view without altering `navSelection`.
  - **Lesson** → open `LessonDetail`.
  - **Theme** / **Tag** → navigate to Library scoped to that **Theme** or `All` filtered by that **Tag**.
  - **Calendar Event** / **Todo** → switch to **Calendar** and open the matching inspector drawer (exposing minimal store helpers if not already public).
  - **Inbox** item → switch to **Inbox** and select that `relativePath` in the queue.
  - **Timetable Week** → switch to **Timetable** loaded on `weekStartDate`.
  - **New Todo** / **New Calendar Event** commands → switch to **Calendar** and focus the inline quick-add **Todo** bar or trigger the quick-add event popover for today.
  - **Print Today's Slots** / `⌘P` → resolve the contextual `ResolvePrintBatchInput` (active **Lesson**, inspected **Asset**/**Asset Group**, or today's weekday on the current **Timetable Week**) and open `PrintBatchModal`.
- **Discoverability & Chord Indicator**:
  - Add a subtle clickable `⌘K` search button in the sidebar (matching dark charcoal sidebar styling).
  - Render a small non-intrusive bottom-corner `g …` badge whenever the `g`-chord is armed.

## Testing Decisions

Good tests verify observable external behavior at the highest practical seam rather than internal component state or TypeScript re-implementations of **Vault** logic (`ADR-0004`):

- **Rust Unit & Session-Dispatch Tests** (highest backend seam: `Vault` + `VaultSession` with real SQLite and `TempDir`):
  - Empty-query fallback returning recently updated **Lessons** and **Assets** ordered by `updated_at DESC`.
  - Fuzzy subsequence matching (`"snfl"` → *"Senses Flashcards"*), multi-token AND matching (`"senses pdf"`), and Unicode/CJK matching (`"天气"`).
  - Title-first ranking (exact > prefix > fuzzy title > secondary field), `titleMatchIndices` accuracy (including multi-byte CJK strings), and secondary `matchHint` generation (`Prop: …`, `Contains: …`, `Tag: …`).
  - Open **Todos** ranked strictly ahead of completed **Todos**; completed **Todos** still findable on search.
  - Live **Inbox** file/subfolder search and **Timetable Week** note, month/year, and deterministic relative (`today` override: *"this week"*, *"next week"*, *"last week"*) matching.
  - Per-section `limitPerGroup` capping and `tauri-specta` TypeScript bindings drift test.
- **Pure Frontend Unit Tests** (Vitest):
  - `fuzzysort` command matcher ranking, alias hits (`> zip`, `> prep`), context-aware boosting, and highlight index accuracy.
  - Shortcut & `g`-chord router: macOS bindings, `/` and `:`, 800ms `g`-chord timeout and cancellation, blocking-modal suppression, text-input/`NotesEditor` suppression of Vim keys while keeping `⌘K`/`⌘⇧P` active.
  - Session recents store: MRU ordering, deduplication, 8-item cap, and reset on **Vault** switch.
- **Rust-Backed End-to-End UI Integration Tests** (Vitest + `@testing-library/svelte` backed by the real Rust `Vault` stdio bridge, mocking only `DesktopShellAdapter` and `PdfRenderer`, following prior art from the **Calendar** and **Timetable** integration suites):
  - Opening Search Mode via `⌘K`, `/`, and sidebar `⌘K` button; fuzzy + CJK queries against real SQLite; inline character highlight marks and secondary match hints.
  - Strict two-mode separation: typing `>` switches to Command Mode and deleting `>` returns to Search Mode; `⌘⇧P` and `:` open directly in Command Mode; right-aligned macOS + Vim keycaps render from the single registry.
  - Selecting an **Asset** / **Asset Group** from **Timetable** opens its inspector drawer in-place without leaving **Timetable**; selecting **Lesson**, **Theme**, **Tag**, **Calendar Event**, **Todo**, **Inbox** item, and **Timetable Week** navigates accurately; `⌘Enter` triggers `DesktopShellAdapter.quickLook`.
  - Empty state displays session **Recently Opened** (and falls back to Rust **Recently Updated** when fresh).
  - Keyboard UX: `⌃J`/`⌃K`/`⌃N`/`⌃P`, `Escape` focus restoration, IME `isComposing` guard, global shortcuts (`⌘1`–`⌘5`, `⌘,`, `⌘N`, `⌘P`), `g`-chord navigation with `g …` badge and timeout, blocking-modal suppression, and Tier 2 workspace `h`/`l` (**Timetable**/**Calendar**) and `j`/`k` (**Inbox**).

## Out of Scope

- **Tier 3 Full Vim Canvas Navigation**: Visible keyboard focus cursor (`h`/`j`/`k`/`l`/`Enter`) inside **Asset** grids, **Lesson** grids, **Timetable** **Slots**, and **Calendar** month cells (tracked separately on the roadmap).
- **Persisted Search / Recents History in SQLite**: Recents are strictly session-only in memory with zero DB migrations.
- **Destructive Actions in Command Mode**: Deleting **Lessons**, **Assets**, **Asset Groups**, **Themes**, **Calendar Events**, or trashing **Inbox** items stays in dedicated UI confirmation flows.
- **Parameterized Inline Creation Commands** (such as typing `> todo Buy glue sticks` directly in the palette input): Create commands jump cleanly to existing modals or inline quick-add bars.
- **User-Customizable Keybinding Editor**: Shortcuts are curated defaults defined in the central registry.
- **MCP Changes**: The Command Palette is a desktop GUI navigation and search surface; `lesson-vault-mcp` already exposes `search_vault` and workspace tools.

## Further Notes

- Architectural rationale for choosing a hand-rolled Svelte 5 palette, Rust `nucleo-matcher` global search, and a single shared command/shortcut registry is recorded in `ADR-0014`.
- All UI labels, empty states, section headers, and command titles must strictly adhere to `GLOSSARY.md` (for example, **Theme**, **Tag**, **Lesson**, **Prop**, **Asset**, **Asset Group**, **Vault**, **Inbox**, **Bundle**, **Timetable**, **Schedule Template**, **Timetable Week**, **Slot**, **Print Profile**, **Prep Checklist**, **Calendar**, **Calendar Event**, **Todo**).
