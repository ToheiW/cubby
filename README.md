# Cubby

**A calm, offline-first macOS workspace for teachers to organize reusable lessons, plan weekly timetables, track physical prep, and print or export classroom-ready bundles.**

No cloud accounts, no subscriptions, and no lock-in — your entire teaching library lives in one portable **Vault** folder on your Mac (or iCloud Drive) that stays readable in Finder forever.

![Cubby Weekly Timetable](docs/screenshots/timetable.png)

---

## Why Cubby?

Weekly lesson prep usually means hunting through nested folders for last year's flashcards, remembering which worksheet needs laminating, checking when the school performance interrupts your week, and manually zipping files so they open cleanly on a school computer.

Cubby brings those pieces together in one fast, local desktop app built for real classroom routines:

- **Capture without friction:** Drop PDFs, PowerPoints, Word docs, images, or audio clips onto the Cubby Dock icon or into the **Inbox**, then file them when you have a minute.
- **Organize once, reuse for years:** Group reusable **Assets**, **Asset Groups**, **Lessons**, and physical **Props** under **Themes** and **Tags** so everything carries cleanly from school year to school year.
- **Plan real school weeks:** Build a steady **Schedule Template**, then adapt any **Timetable Week** for holidays, Days Off, extra days, and one-off tweaks without breaking your default schedule.
- **Track physical prep & print in batches:** Track *Print*, *Laminate*, and *Cut* **Prep Steps** per week, mark durable laminated sets as **Already Made**, and batch-print straight to your school copier using reusable **Print Profiles**.
- **Send clean Bundles over WeChat:** Export any week (or ad-hoc set of **Lessons**) into a Windows-safe, macOS-clutter-free `.zip` **Bundle** with a live WeChat size indicator, weekly schedule overview, and printable **Prop** checklist.

---

## Inside Cubby

### Reusable Curriculum Library
Keep worksheets, flashcards, craft templates, slides, audio tracks, and text-only activity notes organized by **Themes** and **Tags**. Bundle related files into **Asset Groups** (like a craft template + finished example photo), preview PDFs and Office documents instantly with native macOS Quick Look (`Space`), and link items into **Lessons** alongside stateless physical **Props**.

![Cubby Curriculum Library](docs/screenshots/library.png)

### Weekly Timetable, Prep Checklist & Bundles
Drag **Lessons**, **Assets**, and **Asset Groups** onto your weekly grid, park flexible items in the **Unscheduled Tray**, and see school **Calendar Events** right in each day's header. Open the **Prep Checklist** to see everything left to print, laminate, or cut—or click **Export Week as Bundle** to generate a clean `.zip` ready to drop into WeChat for a Windows school PC.

### School Calendar & Todos
Keep big-picture school dates (*Spirit Week*, *Winter Lantern Walk*, *Staff Meetings*, *Christmas Performance*) and non-prep **Todos** (*Send permission slips*, *Order cardstock*) in one calm view without cluttering your reusable **Timetable** or **Lessons**.

![Cubby School Calendar and Todos](docs/screenshots/calendar.png)

### Instant Search & Keyboard Navigation (`⌘K`)
Move around your **Vault** without touching the mouse using Cubby's two-mode Command Palette:

| Shortcut | Action |
| --- | --- |
| `⌘K` or `/` | **Search Mode** — fuzzy-search **Lessons**, **Assets**, **Asset Groups**, **Themes**, **Tags**, **Calendar Events**, **Todos**, **Inbox** items, and **Timetable Weeks** (English & CJK) |
| `⌘⇧P`, `:`, or type `>` | **Command Mode** — run any action and discover shortcuts via right-aligned keycaps |
| `⌘1`–`⌘5` or `g i` / `g t` / `g c` / `g a` / `g n` | Jump straight to **Inbox**, **Timetable**, **Calendar**, **All**, or **No Theme** |
| `⌘N` / `⌘⇧N` / `⌘⇧T` | New **Lesson** / New Text **Asset** / New **Todo** |
| `⌘P` / `⌘,` | Context-aware Batch Print / Settings |
| `[` `]` or `h` `l` | Previous / Next week (**Timetable**) or month (**Calendar**) |
| `j` `k` & `Space` | Navigate **Inbox** queue & native macOS Quick Look |

---

## Your Files Stay Yours

- **100% Offline & Private:** Zero cloud servers, accounts, analytics, or external dependencies.
- **Human-Readable Vault Folder:** Every imported file lives in your chosen **Vault** folder with its original filename preserved alongside a local SQLite database (`vault.db`).
- **Safe by Default:** Importing always copies files (never silently deleting originals), and deletions route through recoverable macOS Trash.
- **Bilingual Ready:** Handles mixed English and Chinese (CJK) titles, filenames, search queries, and Windows-safe `.zip` **Bundles** cleanly.

---

## Installing on macOS

Cubby is a native macOS app built with Tauri v2, Rust, and Svelte 5. To build and install **Cubby** (`/Applications/Cubby.app`, including the embedded local iPhone Sync server), the companion **Cubby Print** standalone batch printer (`/Applications/Cubby Print.app`), and the optional **MCP server** (`lesson-vault-mcp`):

### Prerequisites
- macOS with Xcode Command Line Tools
- [Rust](https://rustup.rs/) (stable) and [Node.js](https://nodejs.org/) (v20+)

### Build & Install

```bash
git clone https://github.com/ToheiW/cubby.git
cd cubby
npm install
npm run install:mac
```

Selective installs are also available:

```bash
npm run install:cubby   # Cubby.app + lesson-vault-mcp only
npm run install:print   # Cubby Print.app + ~/.local/bin/cubby-print only
npm run install:mcp     # Refresh lesson-vault-mcp inside an existing Cubby.app
```

---

## Optional: AI Co-Planning via MCP (`lesson-vault-mcp`)

Cubby ships a local, headless Rust MCP server (`lesson-vault-mcp`) so local AI assistants (Claude Desktop, Gemini CLI, Antigravity) can search your **Vault**, triage your **Inbox**, save new materials, co-plan **Timetable Weeks**, and safely batch-print — even while Cubby is closed (and triggering a live UI refresh when Cubby is open side-by-side).

<details>
<summary>Setup instructions & available MCP tools</summary>

### Quick Config
Generate a ready-to-paste `mcpServers` JSON snippet pointing to your installed binary:

```bash
# Auto-discover Cubby's last-opened Vault
/Applications/Cubby.app/Contents/MacOS/lesson-vault-mcp --print-config

# Or pin to a specific Vault folder
/Applications/Cubby.app/Contents/MacOS/lesson-vault-mcp --print-config --vault "/path/to/MyVault"
```

Merge the printed JSON into your client's MCP config:
- **Claude Desktop:** `~/Library/Application Support/Claude/claude_desktop_config.json`
- **Gemini CLI:** `~/.gemini/settings.json`
- **Antigravity:** `~/.gemini/antigravity/mcp_config.json`

`lesson-vault-mcp` resolves your **Vault** in order: `--vault <path>` → `LESSON_VAULT_PATH` env var → Cubby's last-opened **Vault**.

### Safety & Capabilities
- **Search & Library:** Search **Vault**, inspect **Inbox** items, create/update **Lessons**, **Props**, **Assets**, **Asset Groups**, **Themes**, and **Tags**, and triage **Inbox** items.
- **Timetable & Prep:** Inspect the **Schedule Template** and **Timetable Weeks**, atomically schedule/move items, manage week overrides, and check weekly **Prop** & **Prep Checklists**.
- **Calendar & Todos:** Read and manage **Calendar Events** and **Todos**.
- **Safe Batch Printing:** Two-phase plan-then-confirm printing with live IPP printer telemetry (`printer_status`, `plan_timetable_day_print`, `plan_file_print_batch`, `submit_print_batch`).
- **Built-in Prompts:** `triage-inbox`, `save-to-vault`, and `plan-week`.
- **Non-destructive by default:** Permanent top-level deletes, **Vault** switching, global **Schedule Template** overwrites, and disk **Bundle** exports are intentionally omitted from MCP.

</details>

---

## Development & Roadmap

```bash
npm test                 # Rust-backed Vitest frontend & integration suite
npm run check            # Svelte & TypeScript type checking
cargo test --workspace   # Rust Vault, MCP, and cubby-print test suites
```

- See [ROADMAP.md](ROADMAP.md) for planned features.
- See [GLOSSARY.md](GLOSSARY.md) and [docs/adr/](docs/adr/) for domain language and architecture decisions.
