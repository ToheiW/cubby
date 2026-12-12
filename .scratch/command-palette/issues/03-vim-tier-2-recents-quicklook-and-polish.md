# 03: Tier 2 Vim navigation, session recents, Quick Look, and polish

**What to build:** Complete the keyboard-first experience with Tier 2 Vim navigation across the Command Palette and views, session-only per-**Vault** Recently Opened empty-state history, `⌘Enter` Quick Look from Search Mode, and full input/pointer polish. After this ticket lands, a teacher can navigate entirely from home row (`/` Search, `:` Command, `⌃J`/`⌃K`/`⌃N`/`⌃P` inside the palette, `g`-chords for workspaces with a subtle corner indicator, `h`/`l` in **Timetable**/**Calendar**, `j`/`k` in **Inbox**), bounce instantaneously between recently opened **Vault** items via `⌘K` → `↵`, and preview file **Assets** with `⌘Enter`.

**Blocked by:** 02: Command Mode, central command registry, and global macOS shortcuts

**Status:** ready-for-agent

- [ ] Inside the Command Palette, `⌃J` / `⌃N` move selection down and `⌃K` / `⌃P` move selection up alongside `↓` / `↑`, with a compact footer legend (`> commands · ⌃J/⌃K move · ↵ open · ⌘↵ Quick Look`).
- [ ] Outside text inputs and blocking modals, `/` opens Search Mode, `:` opens Command Mode (`>`), and two-key `g`-chords (`g i` **Inbox**, `g t` **Timetable**, `g c` **Calendar**, `g a` All, `g n` No Theme) navigate cleanly within an 800ms window—showing a subtle bottom-corner `g …` indicator while armed and cancelling immediately on `Escape`, timeout, or any unrelated key.
- [ ] Vim keycap badges (`g i`, `g t`, `g c`, `g a`, `g n`, `h` / `l`, `j` / `k`) display alongside macOS shortcuts in Command Mode from the single command registry.
- [ ] View-local Tier 2 Vim aliases work when no text input or blocking modal is active: `h` / `l` step previous/next week in **Timetable** and previous/next month in **Calendar** (alongside `[` / `]`), and `j` / `k` navigate the **Inbox** queue (alongside `↓` / `↑`).
- [ ] Empty Search Mode displays session-only in-memory **Recently Opened** items (up to 8 per **Vault**, deduplicated MRU, cleared automatically on **Vault** switch with zero DB changes), backed by Rust **Recently Updated** **Lessons** and **Assets** when the session list is empty.
- [ ] Pressing `⌘Enter` on a highlighted file **Asset** in Search Mode invokes native macOS Quick Look directly (no-op for text-only **Assets** or non-**Asset** rows).
- [ ] Edge-case polish holds across all inputs: IME `isComposing` prevents premature `Enter`/`Escape` during CJK input, stationary mouse pointers never override keyboard selection, and active rows stay scrolled into view (`scrollIntoView`).
- [ ] Unit tests and Rust-backed Vitest integration tests cover `⌃J`/`⌃K`/`⌃N`/`⌃P`, `/` and `:`, `g`-chord timing/cancellation/indicator, `h`/`l`/`j`/`k` view navigation, session recents + **Vault**-switch clearing + Rust fallback, `⌘Enter` Quick Look, and IME/hover guards.
