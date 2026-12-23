# Product

<!-- impeccable:product-schema 1 -->

## Platform

web

## Users

- **Primary user:** One early-years / primary teacher preparing lessons on a personal Mac at home (often offline) and transferring print-ready weekly prep packages via WeChat to a Windows school computer for printing and classroom delivery.
- **Scope:** Personal single-teacher desktop tool, not a multi-tenant team or commercial SaaS product.
- **Secondary operator (non-human):** Local AI assistants operating on the same **Vault** through the bundled headless Rust MCP server (`lesson-vault-mcp`) to search, triage the **Inbox**, save materials, and co-plan **Timetable Weeks** alongside the live GUI.

## Product Purpose

Cubby (*Lesson Asset & Prep Vault*) is an offline-first macOS desktop workspace for capturing, organizing, reusing, and scheduling teaching materials across school years, then exporting a week's worth of lessons, files, and physical classroom requirements into a single clean, print-ready `.zip` **Bundle**.

Success means weekly lesson prep takes minutes instead of hunting across nested Finder folders: newly captured materials drop cleanly into the **Inbox**, existing **Lessons**, **Assets**, and **Asset Groups** are easy to find and reuse year after year, weekly **Timetable** planning reflects real school-week exceptions without breaking the default schedule, and every exported **Bundle** transfers reliably over WeChat and opens cleanly for printing on a Windows school PC.

## Positioning

Unlike general note apps, cloud drives, or plain Finder folders, Cubby combines five tightly coupled mechanisms in one local-first tool:

1. **Visual, reusable curriculum library** organized around domain-specific **Themes**, **Tags**, **Lessons**, stateless **Props**, standalone **Assets**, and flat exclusive **Asset Groups** that carry forward cleanly across school years.
2. **One-click WeChat-sized, Windows-safe print-ready `.zip` Bundles** with live WeChat file-size tiers (under 100 MB green, 100–200 MB amber, over 200 MB red), sanitized Windows-safe filenames, zero macOS archive clutter (`__MACOSX`, `.DS_Store`), and a unified printable PDF prep guide containing the weekly schedule overview (from the **Timetable**), **Prop** checklist, and **Lesson**/**Asset** reference sheets.
3. **Weekly Timetable planning** built from an editable **Schedule Template** that projects onto **Timetable Weeks** with week-only overrides (Days Off, extra days, hidden/reordered rows, slot notes/overrides) and a per-week **Unscheduled Tray** included in weekly **Bundles**.
4. **Frictionless macOS capture and Inbox triage** supporting Dock drops (including cold launch), Finder integration, native macOS Quick Look previews (including Office files and PDFs), batch triage, and recoverable macOS Trash.
5. **Local AI co-planning via MCP** (`lesson-vault-mcp`) backed directly by the same Rust **Vault** engine, triggering live GUI refreshes when Cubby is open and enforcing strict non-destructive safety boundaries.

## Operating Context

- **Prep environment:** Personal MacBook (macOS desktop, offline-capable, default window 1280×820, minimum 960×640), running Cubby as a Tauri v2 desktop app (`com.lessonvault.app`) with webview UI and native macOS integrations.
- **Storage & portability:** One self-contained, human-readable **Vault** folder on local disk or iCloud Drive (`vault.db` SQLite database plus managed files and `inbox/`), with no cloud accounts, servers, or lock-in.
- **Transfer & classroom delivery:** Exported `.zip` **Bundles** are revealed in Finder, dragged into WeChat to send to a school Windows PC, unzipped without filename errors, and printed or displayed in class.
- **Typical teaching materials:** PDFs, Office documents (Word/PowerPoint/Excel), images, flashcards, craft templates, audio clips, text-only activity notes, and physical classroom **Props** (e.g., tambourines, blindfolds, craft supplies).
- **AI-assisted workflow:** External MCP clients (Gemini CLI, Antigravity, Claude Desktop) can inspect the **Vault**, triage **Inbox** items, save new materials, and plan **Timetable Weeks** even when the GUI is closed.

## Capabilities and Constraints

- **Confirmed runtime & architecture:** Tauri v2 desktop shell (Rust backend + SQLite + native ZIP exporter + Vite/Svelte 5/Tailwind CSS frontend webview).
- **Platform classification:** Recorded as `web` for Impeccable (HTML/CSS/Tailwind rendered in a Tauri desktop webview), specifically targeting **macOS desktop** (`minWidth: 960`, `minHeight: 640`) with macOS-native Quick Look, Finder reveal, Dock icon drops, and macOS Trash.
- **Offline & privacy constraint:** 100% local-first offline operation — no cloud accounts, authentication, telemetry, analytics, or external SaaS dependencies.
- **Strict domain terminology:** All UI copy, docs, and workflows must use the canonical terms from `GLOSSARY.md` (**Theme**, **Tag**, **Lesson**, **Prop**, **Asset**, **Asset Group**, **Vault**, **Inbox**, **Bundle**, **Timetable**, **Schedule Template**, **Timetable Week**, **Slot**, **Unscheduled Tray**) and avoid forbidden synonyms (*Unit*, *Category*, *Label*, *Keyword*, *Lesson Card*, *Supply*, *Attachment*, *Folder/Pack/Kit*, *Workspace/Library*, *Calendar/Planner*, *Period/Block/Cell*, *Parking lot/Backlog*).
- **File safety & compatibility:** Local imports are copy-only (originals untouched unless explicitly trashed via confirmed recovery-safe macOS Trash); **Vault** files remain readable outside the app; exported **Bundles** strip macOS metadata clutter and sanitize filenames for Windows while preserving CJK/bilingual names safely.
- **MCP safety boundaries:** The MCP server intentionally omits permanent top-level deletes, multi-**Vault** switching, global **Schedule Template** editing, and disk **Bundle** exports; only validated `inbox/` items can be moved to macOS Trash.
- **Deliberately out of scope / undecided:** Multi-user collaboration, cloud sync backend, mobile/tablet apps, in-app PDF or Office document editing, and commercial packaging/distribution.

## Brand Commitments

- **Product name:** **Cubby** (long title: *Cubby — Lesson Asset & Prep Vault*).
- **Terminology commitment:** Strict adherence to `GLOSSARY.md` across every screen, modal, tooltip, empty state, and exported artifact.
- **Existing app icons:** Packaged in `src-tauri/icons/`.
- **Binding visual commitments:** None formally locked in beyond macOS desktop fit and the constraints recorded above (no established `DESIGN.md` yet).

## Evidence on Hand

- `GLOSSARY.md` — Canonical domain vocabulary and avoid-list.
- `README.md` — Build/install workflow and complete `lesson-vault-mcp` resource, tool, prompt, and safety documentation.
- `docs/architecture.md` and `docs/adr/0001–0010` — Architecture and decision records covering Tauri v2, managed **Vault**, standalone **Assets**, Rust-backed testing, snapshot sync, flat exclusive **Asset Groups**, native Quick Look previews, filesystem-backed **Inbox**, **Timetable** snapshots, and the standalone MCP server.
- `lesson_asset_prep_vault_spec.md` — Original v1 MVP specification (historical context; current product already implements **Timetable**, **Asset Groups**, **Inbox**, and MCP beyond v1).
- `src/` — Existing runnable Svelte 5 + Tailwind CSS v4 frontend implementation and Rust-backed test suite.
- `src-tauri/icons/` — Existing macOS app icon set.
- `ui mockup.jpeg` — Early concept reference (not a locked design spec).
- **Absences (do not fabricate):** Because Cubby is a personal single-teacher tool, there are no external customer testimonials, user counts, public benchmarks, pricing tiers, or press quotes. Future work must never invent them.

## Product Principles

1. **Local-first permanence over cloud convenience:** Everything lives in one portable, human-readable **Vault** folder that works completely offline and never traps the teacher's files.
2. **Capture without friction, organize once, reuse for years:** Getting a file into the **Inbox** takes a single drop; once filed into **Themes**, **Lessons**, **Assets**, or **Asset Groups**, it stays immediately findable and schedulable across future school years.
3. **Bridge home prep to classroom execution reliably:** Every workflow terminates cleanly in what actually happens on Monday morning — WeChat-sized, Windows-safe `.zip` **Bundles** and crisp, printable **Prop** checklists and weekly overviews.
4. **Protect the default schedule while honoring real-world exceptions:** **Schedule Templates** define the steady rhythm, while **Timetable Weeks** absorb holidays, Days Off, extra days, and one-off tweaks without corrupting the template.
5. **Exact domain language and safe automation:** Both the desktop UI and the local MCP server speak the same **Vault** vocabulary and favor non-destructive, reversible operations.

## Accessibility & Inclusion

- **Bilingual / CJK readiness:** Filenames, titles, **Theme**/**Tag** names, notes, search queries, Windows-safe `.zip` paths, and exported printable PDF prep guides must handle mixed English and Chinese (CJK) text cleanly without truncation bugs or encoding/sanitization breakage.
- **Print legibility:** Exported weekly **Prop** checklists and **Timetable** schedule overviews must prioritize high-contrast, clean print legibility on standard school printers.
- **Keyboard & core desktop accessibility:** Support keyboard-friendly triage and navigation, visible focus states, reliable color contrast, and respect for reduced-motion preferences.
