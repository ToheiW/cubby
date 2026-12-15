# Cubby

**Plan your teaching week, capture classroom observations and photos, and carry it all into class on iPhone.**

Cubby brings curriculum planning, weekly prep, student **Observations**, **Photo Activities**, and reporting together in a single local **Vault**. Build your week from reusable materials, log classroom moments and photos on Mac or iPhone, draft monthly and semester reports, and sync directly over local Wi-Fi — offline-first and without a Cubby account.

[Classroom Hub](#classroom-hub) · [Explore the iPhone app](#cubby-on-iphone) · [Install on Mac](#installing-on-macos) · [Set up iPhone](#setting-up-iphone)

![Cubby Weekly Timetable](docs/screenshots/timetable.png)

---

## From Inbox to classroom

1. **Collect materials.** Drop a worksheet, slide deck, image, or audio clip onto the Mac Dock icon. File it from the **Inbox** when you have time.
2. **Plan the week.** Start with your **Schedule Template**. Move a lesson around a school event or add a day off without changing future weeks.
3. **Prepare the room.** Batch-print worksheets with saved **Print Profiles**. Track what needs cutting or laminating and mark reusable sets as **Already Made**.
4. **Capture the day.** Log quick `@Student #domain` **Observations** and **Quotes** from anywhere (`⌘J`), import **Classroom Photos** on Mac or iPhone, and let opt-in on-device CoreML face matching speed up tagging.
5. **Take it with you & report calmly.** Sync over local Wi-Fi to iPhone, export WeChat-ready `.zip` **Bundles** for a Windows school PC, and turn collated evidence into **Monthly Reports** and **Semester Photo Reports**.

---

## Cubby on Mac

### Reusable Curriculum Library
Keep worksheets, flashcards, craft templates, slides, audio tracks, and text-only activity notes organized by **Themes** and **Tags**. Bundle related files into **Asset Groups** (like a craft template + finished example photo), preview PDFs and Office documents instantly with native macOS Quick Look (`Space`), and link items into **Lessons** alongside physical **Props** like puppets or counting blocks.

![Cubby Curriculum Library](docs/screenshots/library.png)

### Weekly Timetable, Prep Checklist & Bundles
Drag **Lessons**, **Assets**, and **Asset Groups** onto your weekly grid, park flexible items in the **Unscheduled Tray**, and see school **Calendar Events** right in each day's header. Open the **Prep Checklist** to see everything left to print, laminate, or cut—or click **Export Week as Bundle** to generate a clean `.zip` ready to drop into WeChat for a Windows school PC.

### School Calendar & Todos
Keep big-picture school dates (*Spirit Week*, *Winter Lantern Walk*, *Staff Meetings*, *Christmas Performance*) and non-prep **Todos** (*Send permission slips*, *Order cardstock*) in one calm view without cluttering your reusable **Timetable** or **Lessons**.

![Cubby School Calendar and Todos](docs/screenshots/calendar.png)

---

## Classroom Hub

Manage your **Class** roster, daily **Observations**, **Photo Activities**, and end-of-period reports in one unified workspace shared across Mac and iPhone.

### Daily Log, Quick Capture & Coverage Radar
Capture dated **Observations**, verbatim **Quotes**, and developmental **Milestones** from anywhere (`⌘J`, `⌘K` starting with `@`, or inline `@Student #domain` quick capture). Triage waiting **Unsorted Notes** with one-click Convert, atomic Split, or Dismiss, and glance at the **Coverage Radar** to spot which **Students** need notes or a fresh quote before report week.

![Cubby Classroom Daily Log and Coverage Radar](docs/screenshots/classroom-daily-log.png)

### Photo Activities & On-Device CoreML Face Tagging
Organize **Classroom Photos** by **Semester** and reporting category (*English*, *IB*, *Art*), track manual **Activity Roster** counts with missing students surfaced first, and assemble parent-ready sets with **Pick for Parents**. For opted-in **Students**, bundled FP16 CoreML models (`YuNet` + `SFace`) run 100% offline on the Apple Neural Engine to suggest one-tap face tags — keeping raw embedding vectors strictly in a device-local cache outside `vault.db` and never syncing biometrics.

![Cubby Classroom Photo Activities](docs/screenshots/classroom-photos.png)

### Monthly Narrative & Semester Photo Reports
Turn classroom evidence into finished reports without digging through scattered notes:
- **Monthly Report Studio:** Group related **Observations** into chronological **Progressions** or **Duplicate Clusters** (**Collation Groups**), cite observations across customizable **Report Sections** side-by-side with your Markdown draft, and catch previously used **Quotes** automatically.
- **Semester Photo Reports:** Track each **Student**'s *Ready* and *Done* status across reporting categories (two activities from different categories, 2–3 photos each) and export clean, parent-ready folders in one click.

![Cubby Monthly Narrative Report Studio](docs/screenshots/classroom-reports.png)

### Classroom Storage Archiving, Pruning & Legacy Migration
Keep multi-year photo libraries fast and lightweight on both Mac and iPhone:
- **Archive & Offload:** Archive finished **Semesters** on Mac so paired iPhones automatically skip and safely **Offload** archived photos after verified sync (always keeping avatars, activity covers, and enrolment portraits intact, and re-downloading automatically if a **Semester** is unarchived).
- **Export & Prune:** Free MacBook disk space with a guided two-step **Export & Prune Photos…** workflow — optionally export a clean `<Semester>/<Activity>/` archive (+ **Semester Reports**) first, choose *Prune all photos* or *Keep Semester Report Selections*, and move pruned files to reversible macOS Trash while preserving **Activity Rosters**, **Photo Tags**, and reports across devices.
- **One-Time Legacy Migration Importer:** Migrate existing standalone **FieldNotes** (`fieldnotes.db`), **Photo Coverage** (`PhotoVault/`), or both together into one unified **Class** via WAL-safe read-only temporary copies, dry-run **Student Match Review**, SHA-256 verification, and deterministic UUIDv5 re-run safety.

![Cubby Settings Classroom Storage and Archiving](docs/screenshots/classroom-storage.png)

### Instant Search & Keyboard Navigation (`⌘K`)
Move around your **Vault** without touching the mouse using Cubby's Command Palette and Vim-style chords:

| Shortcut | Action |
| --- | --- |
| `⌘K` or `/` | **Search Mode** — fuzzy-search **Lessons**, **Assets**, **Asset Groups**, **Themes**, **Tags**, **Calendar Events**, **Todos**, **Inbox**, **Timetable Weeks**, **Students**, and **Observations** (English & CJK) |
| `⌘K` then `@...` or `⌘J` | **Quick Observation Capture** — log an **Observation** or **Unsorted Note** without leaving your current view |
| `⌘⇧P`, `:`, or type `>` | **Command Mode** — run any action and discover shortcuts via right-aligned keycaps |
| `⌘1`–`⌘5` or `g i` / `g t` / `g c` / `g a` / `g n` | Jump straight to **Inbox**, **Timetable**, **Calendar**, **All**, or **No Theme** |
| `g d` / `g p` / `g s` / `g r` | Jump straight to **Classroom** → **Daily Log**, **Photo Activities**, **Students**, or **Reports** |
| `⌘N` / `⌘⇧N` / `⌘⇧T` | New **Lesson** / New Text **Asset** / New **Todo** |
| `⌘P` / `⌘,` | Context-aware Batch Print / Settings |
| `[` `]` or `h` `l` | Previous / Next week (**Timetable**) or month (**Calendar**) |
| `j` `k` & `Space` | Navigate **Inbox** queue & native macOS Quick Look |

---

## Cubby on iPhone

Carry your weekly plan and classroom capture tools in your pocket across five focused tabs — **Timetable** (with weekly **Prep**), **Class** (`Notes | Photos | Roster`), **Gemini**, **Library**, and **Calendar**.

| Timetable | Library | Calendar |
| :---: | :---: | :---: |
| ![Wednesday’s lessons and school events on iPhone](docs/screenshots/iphone-timetable.png) | ![iPhone Library with searchable winter activity notes](docs/screenshots/iphone-library.png) | ![December school calendar and event list on iPhone](docs/screenshots/iphone-calendar.png) |

- **During class**, open the **Prep Checklist**, preview a PDF or slide deck, play a saved audio track, or print directly to a compatible printer configured through your Mac.
- **In the Class tab**, jot quick `@Student #domain` **Observations** and **Unsorted Notes**, check the **Coverage Radar**, multi-select **Classroom Photos** via `PhotosPicker` (or route them from the Share Extension), review on-device CoreML face-suggestion chips, and share **Pick for Parents** sets straight to the iOS Share Sheet.
- **Keep iPhone storage lean** in **Settings → Classroom Storage**: archived **Semesters** automatically skip downloads and safely offload after verified Mac sync (refusing to offload if unpaired or while unsynced local captures exist), showing calm *"Archived on MacBook"* and *"Archived externally"* placeholders while preserving tags and roster counts.
- **For optional AI planning**, enter your own API key in the **Gemini** tab and choose a model for each chat. The key stays in iOS Keychain between requests. Gemini requires internet access and receives your prompts and any Vault content included in the conversation.

---

## Where your files live

On Mac, your **Vault** is a folder you choose. It contains your imported curriculum materials (`assets/`, `inbox/`), separate classroom media (`classroom_photos/`), and a SQLite database (`vault.db`). Imports copy the original files, so you can still open the originals in Finder.

Opt-in face embeddings are stored strictly in a device-local `FaceCache` SQLite file outside the **Vault** — never written into `vault.db`, never synced over LAN, and safely clearable at any time in **Settings → Classroom Storage**.

The iPhone keeps its own private copy. Pairing connects the two devices over an encrypted local connection. You can sync manually or enable automatic sync when your Mac is nearby. Cubby does not require a hosted sync service.

---

## Installing on macOS

Cubby is a native macOS app built with Tauri v2, Rust, Svelte 5, and Apple CoreML. To build and install **Cubby** (`/Applications/Cubby.app`, including the embedded local iPhone Sync server and bundled CoreML face worker), the companion **Cubby Print** standalone batch printer (`/Applications/Cubby Print.app`), and the optional **MCP server** (`lesson-vault-mcp`):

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

## Setting up iPhone

Install full Xcode on your Mac, sign in with your Apple ID, and connect an unlocked iPhone running iOS 17 or later over USB. From the repository root, install the Rust targets and build the app.

```bash
rustup target add aarch64-apple-darwin aarch64-apple-ios aarch64-apple-ios-sim
npm run install:ios
```

The default build works with a free Apple ID. For the Share Extension, use a paid Apple Developer account with App Groups enabled and run `npm run install:ios -- --with-share-extension` instead.

### Pair your devices

1. Connect both devices to the same Wi-Fi network and open the Vault you want to sync on Mac.
2. In Cubby on Mac, open **Settings → iPhone Sync** and enable **Local Sync**.
3. On iPhone, tap **Pair Mac** and scan the QR code displayed on your Mac. Allow local network and camera access when prompted.
4. Tap **Sync Now** and check that your lessons and classroom data appear before going offline.

---

## Optional AI co-planning on Mac (`lesson-vault-mcp`)

Cubby ships a local, headless Rust MCP server (`lesson-vault-mcp`) so local AI assistants (Claude Desktop, Gemini CLI, Antigravity) can search your **Vault**, triage your **Inbox**, save new materials, co-plan **Timetable Weeks**, assist with classroom **Observations** and **Monthly Reports**, and safely batch-print — even while Cubby is closed (triggering a live UI refresh when Cubby is open side-by-side).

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
- **Classroom & Reporting:** Read **Classes**, **Students**, **Coverage Radar**, **Observations**, **Unsorted Notes**, **Monthly Reports**, and non-biometric **Photo Coverage** summaries; log observations and assist with report drafting.
- **Safe Batch Printing:** Two-phase plan-then-confirm printing with live IPP printer telemetry (`printer_status`, `plan_timetable_day_print`, `plan_file_print_batch`, `submit_print_batch`).
- **Built-in Prompts:** `triage-inbox`, `save-to-vault`, and `plan-week`.
- **Non-destructive & privacy-bounded by default:** Permanent top-level deletes, **Vault** switching, global **Schedule Template** overwrites, disk **Bundle** exports, biometric face data/consent mutations, legacy migration imports, **Semester** archiving, and photo pruning/offloading are intentionally excluded from MCP.

</details>

---

## Development & Roadmap

```bash
npm test                 # Rust-backed Vitest frontend & integration suite
npm run check            # Svelte & TypeScript type checking
cargo test --workspace   # Rust Vault, FFI, MCP, and cubby-print test suites
scripts/verify-ios.sh    # Swift mechanical checks, CubbyCore.xcframework & Swift Testing
```

- See [ROADMAP.md](ROADMAP.md) for planned features.
- See [GLOSSARY.md](GLOSSARY.md) and [docs/adr/](docs/adr/) for domain language and architecture decisions.
