# Cubby

**Plan your teaching week on Mac and take it into class on iPhone.**

Cubby keeps lessons, files, and classroom prep together in a local **Vault**. Build a week from reusable materials, print the worksheets, then open the day's plan on your phone. Once synced, your materials are available offline without a Cubby account.

[Install on Mac](#installing-on-macos) · [Set up iPhone](#setting-up-iphone) · [Explore the iPhone app](#cubby-on-iphone)

![Cubby Weekly Timetable](docs/screenshots/timetable.png)

---

## From Inbox to classroom

1. **Collect materials.** Drop a worksheet, slide deck, image, or audio clip onto the Mac Dock icon. File it from the Inbox when you have time.
2. **Plan the week.** Start with your Schedule Template. Move a lesson around a school event or add a day off without changing future weeks.
3. **Prepare the room.** Batch-print worksheets with saved Print Profiles. Track what needs cutting or laminating and mark reusable sets as **Already Made**.
4. **Take the plan with you.** Sync to iPhone or export a Windows-friendly ZIP with a weekly overview and a printable checklist of physical Props. Check the bundle size before sending it over WeChat.

## Cubby on Mac

### Reusable Curriculum Library
Keep worksheets, flashcards, craft templates, slides, audio tracks, and text-only activity notes organized by **Themes** and **Tags**. Bundle related files into **Asset Groups** (like a craft template + finished example photo), preview PDFs and Office documents instantly with native macOS Quick Look (`Space`), and link items into **Lessons** alongside physical **Props** like puppets or counting blocks.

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

## Cubby on iPhone

Check the next lesson, find a classroom activity, or look ahead to a school event without opening your laptop.

| Timetable | Library | Calendar |
| :---: | :---: | :---: |
| ![Wednesday’s lessons and school events on iPhone](docs/screenshots/iphone-timetable.png) | ![iPhone Library with searchable winter activity notes](docs/screenshots/iphone-library.png) | ![December school calendar and event list on iPhone](docs/screenshots/iphone-calendar.png) |

- **During class**, open the Prep Checklist, preview a PDF or slide deck, or play a saved audio track. You can also print directly to a compatible printer configured through your Mac.
- **Between classes**, file items from the Inbox and check upcoming Todos. With the Share Extension installed, send files to Cubby from other iPhone apps.
- **For optional AI planning**, enter your own API key in the Gemini tab and choose a model for each chat. The key stays in iOS Keychain between requests. Gemini requires internet access and receives your prompts and any Vault content included in the conversation.

## Where your files live

On Mac, your Vault is a folder you choose. It contains your imported files and a SQLite database (`vault.db`). Imports copy the original files, so you can still open the originals in Finder.

The iPhone keeps its own private copy. Pairing connects the two devices over an encrypted local connection. You can sync manually or enable automatic sync when your Mac is nearby. Cubby does not require a hosted sync service.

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
4. Tap **Sync Now** and check that your lessons appear in the Library before going offline.

---

## Optional AI co-planning on Mac (`lesson-vault-mcp`)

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
