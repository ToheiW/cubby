# Vault MCP Server (`lesson-vault-mcp`) — Specification

Status: ready-for-agent

## Problem Statement

Teachers frequently use AI desktop and CLI assistants (such as Gemini CLI, Antigravity, Claude Desktop, and MCP-enabled Gemini desktop clients) to brainstorm teaching plans, generate classroom materials, search through accumulated teaching resources, and organize incoming files. Today, **Cubby** only exposes its **Vault** through the desktop GUI: there is no programmatic way for an AI assistant to search **Lessons**, **Assets**, **Asset Groups**, **Themes**, **Tags**, or **Inbox** items, inspect untriaged PDFs/Office docs/images to classify them, save newly generated materials directly into the **Vault** with the right **Themes** and **Tags**, or autonomously triage the **Inbox** while keeping the open desktop app in sync.

## Solution

Ship a standalone, headless Rust `stdio` Model Context Protocol (MCP) server binary (`lesson-vault-mcp`) built directly on top of the existing Rust **Vault** engine (`ADR-0010`), paired with multi-process SQLite safety and live background GUI refresh in **Cubby**:

- **Zero-friction local MCP server**: Any MCP-capable client launches `lesson-vault-mcp` over `stdio` — working seamlessly whether **Cubby** is open or closed, with no macOS Dock bounce or GUI overhead. The server resolves the target **Vault** automatically from `--vault <path>`, `LESSON_VAULT_PATH`, or Cubby's persisted `last_vault_path` configuration, and includes a `--print-config` CLI flag that prints ready-to-paste MCP client configuration JSON.
- **Focused Library + Inbox tool surface (v1)**: Expose a tight, well-documented set of MCP tools covering **Themes**, **Tags**, **Assets** (file-backed and text-only), **Asset Groups**, **Lessons** (including **Props**), and the **Inbox** — keeping **Timetable** and **Bundles** out of v1 so models pick tools accurately.
- **On-demand file inspection for accurate triage & lookup**: Keep search fast and metadata-based (`title`, `filename`, `notes`, `aims`, **Props**, and **Tags**) while providing an `inspect_item` tool that lets the model read inside any **Inbox** item or file-backed **Asset** on demand — returning extracted text for plain text, PDF, and Office documents, MCP image content blocks (or macOS Quick Look rendered previews) for images and scanned/visual documents, and the absolute disk path.
- **Complete, safe saving into the Vault**: Support importing existing local files (copy-only, directly as organized **Assets** or into the **Inbox**), creating text-only **Assets** and **Lessons** (with **Props** and linked **Assets**/**Asset Groups**), and saving AI-generated content (UTF-8 text or base64 bytes + filename) directly as a new file-backed **Asset** inside the **Vault** without requiring the client to have a separate filesystem-write tool.
- **Taxonomy guardrails, safe autonomy & built-in MCP guidance**: Protect **Themes** behind an explicit `create_theme` tool while keeping **Tags** freeform (reuse existing first, create when needed), omit irreversible top-level deletes (`delete_asset`, `delete_asset_group`, `delete_lesson`, `delete_theme`) and external-file trashing from MCP while exposing recoverable `trash_inbox_items` (macOS Trash, flagged `destructiveHint: true`), and ship a `vault://overview` MCP Resource plus built-in MCP Prompts (such as `triage-inbox`) that guide the assistant to auto-file high-confidence **Inbox** items (including grouping related multi-part files into an **Asset Group**), hold ambiguous/unmatched items in the **Inbox**, and ask before trashing suspected junk.
- **Live side-by-side coexistence with Cubby**: Enable SQLite `PRAGMA busy_timeout` so concurrent MCP and GUI writes never fail with lock contention, and watch `vault.db` / `vault.db-wal` in **Cubby** gated by SQLite `PRAGMA data_version` so external MCP writes trigger an immediate debounced snapshot refresh (`ADR-0005`) without self-write loops.

## User Stories

### Discovery, Lifecycle & Client Setup

1. As a teacher configuring an MCP-capable AI client (such as Gemini CLI, Antigravity, Claude Desktop, or an MCP-enabled Gemini desktop app), I want to run `lesson-vault-mcp --print-config` so that I get ready-to-paste MCP server JSON with the exact binary path without guessing the configuration format.
2. As a teacher with one **Vault** already open in **Cubby**, I want `lesson-vault-mcp` to automatically discover my last-used **Vault** from Cubby's saved configuration when no explicit path is provided, so that setup requires zero path hardcoding.
3. As a teacher who maintains multiple **Vaults** (or wants to pin an AI client to a specific **Vault**), I want to override **Vault** discovery using `--vault <path>` or the `LESSON_VAULT_PATH` environment variable (with `--vault` taking precedence over `LESSON_VAULT_PATH`, which takes precedence over saved config), so that I control exactly which **Vault** the assistant accesses.
4. As a teacher starting an AI session when **Cubby** is closed, I want `lesson-vault-mcp` to operate directly on my **Vault** without launching or requiring the desktop app, so that I can save ideas or triage my **Inbox** from my AI client at any time.
5. As a teacher whose configured **Vault** path does not exist or is missing `vault.db`, I want `lesson-vault-mcp` to fail cleanly on startup with a clear error message on `stderr` (never polluting `stdout` JSON-RPC framing), so that I can diagnose configuration issues immediately.
6. As a teacher running `lesson-vault-mcp` inside an MCP client, I want the server to remain bound to that single **Vault** for the duration of the session without exposing tools to switch or create **Vaults**, so that the assistant cannot accidentally write into another folder on disk.

### Reading, Searching & Exploring the Vault

7. As a teacher starting a chat with my AI assistant, I want the MCP server to expose a `vault://overview` MCP Resource (and an equivalent overview tool for clients that do not read resources automatically) summarizing the **Vault** name, item counts, all **Themes**, and all **Tags**, so that the assistant immediately knows my curriculum structure before searching or saving.
8. As a teacher asking my AI assistant *"what do I have for Weather & Seasons?"*, I want it to list and filter **Assets**, **Asset Groups**, and **Lessons** by **Theme**, **Tag**, `Unassigned` status, **Asset** kind (`image`, `pdf`, `office`, `audio`, `text`, `other`, `group`), unused status, and search query, so that it finds relevant teaching materials accurately.
9. As a teacher searching for a specific classroom resource (such as *"tambourine"*, *"snowman"*, or *"raindrops"*), I want a unified **Vault** search tool that queries across **Lessons** (title, aims, **Props**, **Tags**, linked **Assets**/**Asset Groups**), **Assets** (title, filename, notes, **Tags**), **Asset Groups** (title, notes, **Tags**, member titles/filenames/notes), and optionally **Inbox** filenames/subfolders in one call, so that the assistant doesn't miss matches hidden inside a **Lesson** or **Asset Group**.
10. As a teacher asking my AI assistant about a specific **Lesson**, I want it to fetch the full **Lesson** detail including title, aims, notes, **Props**, **Themes**, **Tags**, linked standalone **Assets**, and linked **Asset Groups** (with their member **Assets**), so that it can summarize, adapt, or extend my teaching plan.
11. As a teacher asking my AI assistant about an **Asset** or **Asset Group**, I want it to fetch full metadata including title, notes, filename, kind, byte size, missing-file status, **Themes**, **Tags**, **Asset Group** membership, linked **Lessons**, and absolute disk path, so that it has complete context before editing or referencing it.
12. As a teacher asking my AI assistant what is waiting in my **Inbox**, I want it to list all untriaged **Inbox** items with their relative paths, subfolder context, filenames, suggested titles, detected **Asset** kinds, MIME types, file sizes, and modification timestamps (optionally filtered by search text or kind), so that it can plan or perform triage.

### On-Demand File Content Inspection (`inspect_item`)

13. As a teacher with vaguely named files in my **Inbox** or **Vault** (such as `IMG_4821.jpg`, `scan003.pdf`, or `handout.docx`), I want the assistant to inspect an **Inbox** item or file-backed **Asset** on demand so that it can understand the actual contents before classifying, summarizing, or answering questions about it.
14. As a teacher whose **Inbox** contains an image (PNG, JPEG, GIF, WebP, etc.), I want `inspect_item` to return a native MCP image content block (downscaled/capped to a sensible size budget when huge) alongside file metadata and absolute path, so that a multimodal model like Gemini can see the image directly without separate filesystem tools.
15. As a teacher whose **Inbox** or **Vault** contains a plain-text, Markdown, CSV, or similar text file, I want `inspect_item` to return the UTF-8 text content (truncated safely to a character budget with a truncation indicator if very large) so that the assistant can read it directly.
16. As a teacher whose **Inbox** or **Vault** contains a modern Microsoft Office document (`.docx`, `.pptx`, `.xlsx`), I want `inspect_item` to extract readable text from the document's XML content (paragraphs, slide text, sheet cells, truncated safely to a character budget) AND optionally return a macOS Quick Look preview image when text is sparse or visual inspection is requested, so that the assistant understands both text-heavy handouts and visual slide decks.
17. As a teacher whose **Inbox** or **Vault** contains a PDF worksheet or craft template, I want `inspect_item` to extract embedded text across pages (truncated safely to a character budget) AND automatically include a rendered preview image (via Quick Look / native preview) when extracted text is empty/sparse (such as a scanned worksheet or visual template) or when a visual preview is explicitly requested, so that scanned PDFs can still be classified accurately.
18. As a teacher whose **Inbox** or **Vault** contains a legacy Office document (`.doc`, `.ppt`, `.xls`) or other visual file where pure text extraction is unavailable, I want `inspect_item` to fall back gracefully to a macOS Quick Look preview image (when available) plus metadata and absolute path rather than failing outright.
19. As a teacher whose **Inbox** or **Vault** contains an audio file or opaque binary file that cannot be extracted as text or image, I want `inspect_item` to return structured metadata (filename, subfolder, MIME type, size, kind, absolute path) with a clear note explaining that inline content extraction is unavailable, so that the assistant can decide whether to classify from context or ask me.
20. As a teacher using `inspect_item`, I want strict path-containment validation (rejecting `..`, absolute paths, or symlinks escaping `vault/inbox/` for **Inbox** items, and validating **Asset** IDs resolve inside `vault/assets/`) so that the inspection tool can never be tricked into reading arbitrary files outside the **Vault**.

### Saving Content Directly into the Vault

21. As a teacher who downloaded a file onto my Mac (such as `~/Downloads/weather-craft.pdf`), I want to tell my AI assistant to save it directly into my **Vault** with specific **Themes**, **Tags**, optional custom title, notes, **Asset Group**, or **Lesson** link, so that it is copied into `assets/<asset_id>/<filename>` and organized in one step without passing through the **Inbox**.
22. As a teacher who wants to stage local files for later review instead of classifying them immediately, I want my AI assistant to copy one or more local files or folders into `vault/inbox/` (preserving subfolder structure and collision suffixing per `ADR-0008`), so that I can review them visually in Cubby's **Inbox** later.
23. As a teacher importing local files through MCP, I want imports to be strictly copy-only (never trashing or modifying original files outside the **Vault**), so that an automated AI action can never remove files from my Downloads or Desktop folders.
24. As a teacher brainstorming an activity idea or quick teacher note in chat, I want my AI assistant to save it as a text-only **Asset** (`AssetKind::Text`) with title, Markdown notes, **Themes**, **Tags**, and optional **Asset Group** or **Lesson** link, so that it lives cleanly alongside my other teaching **Assets**.
25. As a teacher asking Gemini to draft a full teaching plan in chat, I want it to create a **Lesson** directly in my **Vault** with title, learning aims (Markdown), **Themes**, **Tags**, **Props** checklist items, and optional linked existing **Assets** or **Asset Groups**, so that the lesson is immediately ready to schedule or export in **Cubby**.
26. As a teacher asking Gemini to generate a printable worksheet, song lyrics sheet, SVG cutout, or HTML handout in chat, I want it to save that generated content directly as a new file-backed **Asset** (supplying filename + UTF-8 text or base64-encoded bytes, plus optional title, notes, **Themes**, **Tags**, **Asset Group**, and **Lesson** link) written atomically into `assets/<asset_id>/<filename>`, so that generated materials become real files in my **Vault** even when the AI client has no separate filesystem-write tool.
27. As a teacher saving generated file content into my **Vault**, I want the **Vault** to sanitize filenames, enforce a reasonable payload size cap, detect the **Asset** kind and MIME type automatically, and clean up the created asset directory if the database write fails, so that `vault/assets/` never accumulates corrupt or orphaned files.

### Organizing, Editing & Taxonomy Management

28. As a teacher whose assistant needs to refine existing materials, I want it to update a **Lesson**'s title, aims, **Themes**, **Tags**, **Props** (add, edit, reorder, remove), and linked **Assets** / **Asset Groups**, so that I can iterate on lessons conversationally.
29. As a teacher organizing my **Assets**, I want my AI assistant to update an **Asset**'s title, notes, **Themes**, **Tags**, and **Asset Group** membership (single or bulk metadata updates), respecting `ADR-0006` exclusive **Asset Group** ownership rules.
30. As a teacher bundling related materials (such as a craft template PDF, instruction sheet, and example photo), I want my AI assistant to create an **Asset Group**, update its title/notes/**Themes**/**Tags**, and add or remove member **Assets** (enforcing that each **Asset** belongs to at most one **Asset Group** and inherits group **Themes**/**Tags** per `ADR-0006`).
31. As a teacher managing my curriculum **Themes**, I want **Theme** creation to live strictly behind an explicit `create_theme` tool (and `update_theme` for renaming/icon/color updates), and I want saving/triaging tools to reject unknown **Theme** IDs rather than silently creating **Themes**, so that autonomous triage never spawns duplicate **Themes** like *"Weather"* alongside *"Weather & Seasons"*.
32. As a teacher using lightweight **Tags**, I want saving, updating, and triaging tools to accept **Tag** names, reuse existing **Tags** case-insensitively first, and create new **Tags** when genuinely needed (matching Cubby's existing freeform **Tag** model), while also allowing explicit **Tag** renaming when I ask to clean up tags.

### Autonomous Inbox Triage & Safe Cleanup

33. As a teacher saying *"triage my inbox"*, I want the MCP server to provide a built-in `triage-inbox` MCP Prompt and clear tool descriptions encoding my triage rules: check existing **Themes** and **Tags** first, inspect ambiguous filenames via `inspect_item` before guessing, auto-file high-confidence matches immediately, group obvious multi-part sets into an **Asset Group**, leave ambiguous or unmatched-topic items in the **Inbox**, and ask me before trashing suspected duplicates or junk.
34. As a teacher whose AI assistant files **Inbox** items, I want it to promote single items or batches out of `vault/inbox/` into `assets/<asset_id>/<filename>` using the exact same atomic promotion rules as Cubby (supporting custom title, notes, **Themes**, **Tags**, **Lesson** link, existing **Asset Group** or `create_group_title`, and explicit `allow_unassigned`), pruning now-empty subfolders inside `vault/inbox/` automatically.
35. As a teacher whose **Inbox** contains a clearly unwanted screenshot, duplicate, or junk file that I confirm should be removed, I want the MCP server to expose `trash_inbox_items` (annotated with MCP `destructiveHint: true`) that moves only validated `vault/inbox/` files to macOS Trash (recoverable) and prunes empty parent subfolders.
36. As a teacher delegating **Vault** control to an AI assistant, I want permanent top-level database deletions (`delete_asset`, `delete_asset_group`, `delete_lesson`, `delete_theme`) to be omitted from the MCP tool surface altogether, so that irreversible deletions remain exclusively under my visual control inside **Cubby**.

### Concurrent Access & Live Side-by-Side GUI Sync

37. As a teacher using **Cubby** and my AI assistant side-by-side on the same **Vault**, I want concurrent reads and writes from both processes to succeed cleanly without `SQLITE_BUSY` lock errors, so that neither app fails when I'm actively working in both windows.
38. As a teacher watching **Cubby** while Gemini saves a new **Asset**, creates a **Lesson**, creates a **Theme**, or edits metadata via MCP, I want **Cubby** to detect the external `vault.db` change automatically and refresh its UI snapshot live — even when **Cubby** does not have window focus — so that new and updated items appear in real time.
39. As a teacher editing inside **Cubby** normally (with or without MCP running), I want Cubby's own database writes to never trigger redundant self-refresh loops from the external DB watcher, so that UI typing, selection, and autosave remain smooth and responsive.
40. As a teacher switching from one **Vault** to another (or closing back to the Vault Picker) inside **Cubby**, I want the external DB watcher to retarget cleanly to the new **Vault** (or stop watching), never leaking refresh events from a previously opened **Vault**.

## Implementation Decisions

### Standalone Rust MCP Server & CLI Packaging (`ADR-0010`)

- **Dedicated headless binary (`lesson-vault-mcp`)**: Add a standalone Rust binary target linked directly against the library crate (`lesson_vault_lib`) so it starts with zero Tauri/AppKit/WebView initialization and emits strictly JSON-RPC messages on `stdout` (all diagnostics/errors go to `stderr`).
- **Modular Rust organization**: Place MCP server logic in a dedicated domain/task-focused `mcp` module tree (e.g., protocol/transport loop, tool registry & handlers split by domain — taxonomy, library/search, lessons/props, assets/groups, inbox, content inspection — plus resources and prompts), keeping the top-level module focused on server wiring and dispatch rather than a monolithic handler file.
- **CLI flags & Vault path resolution**:
  - Support `--vault <path>`, `--print-config`, and `--help` / `--version`.
  - Resolve the active **Vault** root strictly in order: `--vault <path>` → `LESSON_VAULT_PATH` environment variable → Cubby's persisted `last_vault_path` from the macOS application config directory (`com.lessonvault.app` `config.json`), reusing `VaultConfigStore`.
  - Bind to one opened `Vault` instance for the lifetime of the server process (no `switch_vault` or `create_vault` tools).
  - `--print-config` prints a ready-to-paste `mcpServers` JSON snippet referencing the resolved executable path (and optional `--vault` arg if provided), then exits with code 0.
- **MCP Protocol Implementation**:
  - Implement MCP over newline-delimited JSON-RPC 2.0 on `stdio` (supporting standard MCP lifecycle `initialize`, `notifications/initialized`, `ping`, `tools/list`, `tools/call`, `resources/list`, `resources/read`, `prompts/list`, `prompts/get`), using either a lean, well-maintained Rust MCP SDK or a small, strictly typed JSON-RPC dispatcher with explicit JSON Schemas and MCP tool annotations (`readOnlyHint`, `destructiveHint`, `idempotentHint`, `openWorldHint`).
  - Keep tool errors structured via MCP `isError: true` tool results (for domain/validation errors like unknown **Theme** ID, missing **Inbox** file, or invalid input) so the model can recover and adjust its next call rather than crashing the connection.

### Core Vault Domain Additions

- **SQLite multi-process concurrency (`PRAGMA busy_timeout`)**: Update `Vault` SQLite connection initialization to configure `PRAGMA busy_timeout = 5000` alongside existing `PRAGMA foreign_keys = ON` and `PRAGMA journal_mode = WAL`, ensuring concurrent access between **Cubby** and `lesson-vault-mcp` waits cleanly on transient write locks.
- **Direct content-to-file Asset creation (`create_file_asset_from_bytes`)**:
  - Add a first-class method in the `vault` `assets` submodule that creates a new file-backed **Asset** directly from raw bytes (UTF-8 text or decoded base64) and a requested filename, with optional custom `title`, `notes_markdown`, `theme_ids`, `tag_names`, `lesson_id`, and `group_id`.
  - Enforce filename sanitization (reject empty names, path separators, traversal segments, and hidden `.`-prefixed names), reject empty payloads and enforce a sensible max payload size cap (e.g., 25 MiB) to prevent accidental giant blobs, run `detect_mime_and_kind`, write atomically into `assets/<asset_id>/<filename>`, insert all DB rows in one transaction (enforcing `ADR-0006` group ownership rules), and remove the created asset folder on any SQLite rollback.
- **Unified search helper (or thin MCP composition)**: Compose the existing `Vault` queries (`list_lessons`, `list_asset_library`, `scan_inbox`, `list_themes`, `list_tags`) into a unified search result grouped by entity type with concise summaries, pagination/limit caps (default limit with total counts) so large **Vaults** never flood the model's context window.
- **Shared `QuickLookThumbnailer` seam**: Lift the OS-only `QuickLookThumbnailer` trait and its macOS `QLThumbnailGenerator` FFI implementation into a Tauri-independent module (or shared platform submodule) so both Cubby's `ThumbnailCache` and `lesson-vault-mcp`'s `inspect_item` reuse the exact same content-only Quick Look preview renderer without duplicating Objective-C FFI code.

### MCP Tool, Resource & Prompt Surface (v1 — Library + Inbox)

Keep the v1 tool surface crisp (~15–18 cohesive tools) with rich descriptions and explicit MCP annotations:

- **Resources**:
  - `vault://overview` (JSON): **Vault** name, counts (`themeCount`, `lessonCount`, `assetCount`, `inboxCount`), full list of **Themes** (`id`, `name`, `icon`, `color`), and full list of **Tags** (`id`, `name`).
- **Prompts**:
  - `triage-inbox`: Guides the model to inspect `vault://overview` / `get_vault_overview`, call `list_inbox`, inspect ambiguous filenames via `inspect_item`, auto-file high-confidence matches (grouping obvious multi-part sets into an **Asset Group** via `create_group_title`), leave low-confidence or unmatched-topic items in **Inbox**, never create duplicate **Themes**, and ask the user before calling `trash_inbox_items` on suspected junk.
  - `save-to-vault`: Guides the model to check existing **Themes** and **Tags** first, choose the right save representation (local file import vs generated file **Asset** vs text-only **Asset** vs **Lesson** with **Props**), and confirm what was saved with its **Themes** and **Tags**.
- **Read & Search Tools** (`readOnlyHint: true`):
  - `get_vault_overview`: Returns the same overview payload as `vault://overview` (ensuring compatibility with MCP clients that only use tools).
  - `search_vault`: Searches across **Lessons**, **Assets**, **Asset Groups**, and optionally **Inbox** items with filters (`query`, `theme_id`, `unassigned_only`, `tag_names`/`tag_ids`, `kind`, `unused_only`, `entity_types`, `limit`).
  - `get_lesson`: Returns full `LessonDetail` (aims, **Props**, **Themes**, **Tags**, linked **Assets** and **Asset Groups**).
  - `get_asset`: Returns full **Asset** or **Asset Group** detail (including member **Assets**, linked **Lessons**, and absolute file paths).
  - `list_inbox`: Lists untriaged **Inbox** items with optional substring filter (`query`) and `kind` filter.
  - `inspect_item`: Inspects either an **Inbox** item (by validated `relative_path`) or a file-backed **Asset** (by `asset_id`), with optional `include_preview: bool` and `max_chars` cap:
    - Always returns structured metadata + absolute disk path.
    - **Images**: Returns an MCP `image` content block (resized/re-encoded to keep payload bounded, e.g., max ~1280px / size budget) plus metadata text.
    - **Plain text / Markdown / CSV / JSON / HTML / SVG**: Returns UTF-8 text content capped at `max_chars` (default ~16,000 chars) with truncation note.
    - **OOXML Office (`.docx`, `.pptx`, `.xlsx`)**: Extracts readable text directly from the ZIP XML parts using the existing `zip` dependency (capped at `max_chars`), and attaches a Quick Look preview image (MCP `image` block) when extracted text is sparse or `include_preview` is true.
    - **PDF**: Extracts text across pages (capped at `max_chars`) using a lightweight pure-Rust PDF text extractor (or macOS PDFKit on macOS), and automatically attaches a rendered preview image (Quick Look / first-page render) when extracted text is empty/sparse (scanned worksheet) or `include_preview` is true.
    - **Legacy Office (`.doc`, `.ppt`, `.xls`) & other visual files**: Attaches a Quick Look preview image when available, otherwise returns metadata + clear fallback note.
    - **Audio / opaque binaries**: Returns metadata + absolute path + clear note that inline extraction is unavailable.
- **Taxonomy Tools**:
  - `create_theme`: Explicitly creates a new **Theme** (`name`, optional `icon`, optional `color`). Never triggered implicitly by save/triage tools.
  - `update_theme`: Updates a **Theme**'s name, icon, or color.
  - `rename_tag`: Renames an existing **Tag** across the **Vault**.
- **Save & Organize Tools**:
  - `import_files_to_vault`: Copy-only import of one or more local file paths directly as organized **Assets** with optional `theme_ids`, `tag_names`, `lesson_id`, `group_id` (or `create_group_title`), `title`, and `notes_markdown`. Never touches or trashes original source files.
  - `add_to_inbox`: Copy-only intake of one or more local files or folders into `vault/inbox/` for later triage.
  - `create_text_asset`: Creates a text-only **Asset** (`title`, `notes_markdown`, optional `theme_ids`, `tag_names`, `lesson_id`, `group_id`).
  - `save_generated_file_asset`: Saves AI-generated content (`filename`, UTF-8 `text_content` or `base64_content`, optional `title`, `notes_markdown`, `theme_ids`, `tag_names`, `lesson_id`, `group_id`) directly as a file-backed **Asset** inside `assets/<asset_id>/<filename>`.
  - `update_asset`: Updates an **Asset**'s title, notes, **Themes**, **Tags**, or moves it into/out of an **Asset Group** (plus bulk metadata update support for multiple **Asset** IDs).
  - `manage_asset_group`: Creates or updates an **Asset Group** (title, notes, **Themes**, **Tags**, adding/removing member **Assets**, respecting `ADR-0006`).
  - `create_lesson`: Creates a **Lesson** (`title`, optional `aims_markdown`, `theme_ids`, `tag_names`, `props`, `asset_ids`, `group_ids`).
  - `update_lesson`: Updates a **Lesson**'s title, aims, **Themes**, **Tags**, **Props** (add/update/remove/reorder), and linked **Assets** / **Asset Groups**.
- **Inbox Triage & Safe Cleanup Tools**:
  - `file_inbox_items`: Atomically promotes one or more validated `vault/inbox/` items into organized **Assets** (supporting `title`, `notes_markdown`, `theme_ids`, `tag_names`, `lesson_id`, `group_id`, `create_group_title`, and `allow_unassigned`), pruning empty subfolders inside `vault/inbox/`.
  - `trash_inbox_items` (`destructiveHint: true`): Moves one or more validated `vault/inbox/` items to macOS Trash via `TrashAdapter` and prunes empty parent subfolders.
- **Explicitly excluded destructive tools**: No `delete_asset`, `delete_asset_group`, `delete_lesson`, `delete_theme`, or `trash_original_files` tools are exposed over MCP.

### Live Side-by-Side GUI Coexistence in Cubby

- **External DB change watcher (`VaultDbWatcher`)**:
  - Add a debounced `notify` watcher in the Tauri platform layer (mirroring the existing `InboxWatcher` architecture: generation counter, clean teardown on retarget/drop, ~250–300ms debounce window) watching the active **Vault** root (non-recursively) specifically for writes to `vault.db` and `vault.db-wal`.
  - When a debounced filesystem event fires on `vault.db` / `vault.db-wal`, query `PRAGMA data_version` on Cubby's active SQLite connection inside `VaultSession`. SQLite guarantees `PRAGMA data_version` changes **only** when another connection commits a write — never for writes committed by Cubby's own connection.
  - Emit a `vault-changed` Tauri event to the frontend **only** when `data_version` has advanced since the last observed value, eliminating self-write refresh loops completely.
  - Retarget the watcher alongside `InboxWatcher` whenever a **Vault** is opened, created, or switched, and stop watching when no **Vault** is active.
- **Frontend live refresh integration**:
  - Extend the existing `DesktopShellAdapter` seam with `onVaultChanged(handler)` (parallel to `onInboxChanged`), backed by the `vault-changed` Tauri event in the real shell adapter and a controllable test emitter in `MockDesktopShellAdapter`.
  - Subscribe in the frontend **Vault** store so external `vault-changed` events trigger the existing `refreshSnapshot()` (`GetVaultSnapshot` per `ADR-0005`) whenever a **Vault** is ready — keeping sidebar counts, active **Theme**/**Asset**/**Lesson** views, and open inspectors synchronized in real time without requiring window focus.

## Testing Decisions

### Testing Philosophy

Tests verify observable protocol behavior, filesystem state, SQLite concurrency, and domain invariants — never internal helper functions or private state. Following `ADR-0004`, every test uses the real Rust `Vault` engine, real SQLite database, and `TempDir` — zero in-memory TypeScript or Rust fakes of **Vault** domain logic. Only OS side-effect boundaries (`TrashAdapter`, `QuickLookThumbnailer`, `DesktopShellAdapter`) are substituted in tests.

### Testing Seams & Modules Tested

1. **Primary Seam — MCP JSON-RPC `stdio` Protocol Seam (1 new top-level seam)**:
   - Drive the real `McpServer` over in-memory `Read`/`Write` streams backed by a real `Vault` (`TempDir` + `FakeTrashAdapter` + fake `QuickLookThumbnailer`).
   - Verify end-to-end over JSON-RPC:
     - MCP handshake (`initialize`, `notifications/initialized`, `ping`), `tools/list` schemas and `readOnlyHint`/`destructiveHint` annotations (confirming permanent delete tools and `trash_original_files` are absent), `resources/list` + `resources/read` (`vault://overview`), and `prompts/list` + `prompts/get` (`triage-inbox`, `save-to-vault`).
     - Reading & unified search across **Themes**, **Tags**, **Lessons** (including **Props**), **Assets**, **Asset Groups**, and **Inbox** with filters and limits.
     - `inspect_item` on real temp fixtures for both **Inbox** items and file-backed **Assets**: plain text/Markdown (including truncation), valid `.docx`/`.pptx`/`.xlsx` archives, text PDFs, scanned/empty-text PDFs and legacy Office files (verifying Quick Look preview fallback via fake `QuickLookThumbnailer`), real PNG/JPEG images (verifying MCP `image` content block output), audio/binary fallback notes, and strict rejection of path traversal (`../`) or out-of-**Vault** paths.
     - Saving flows: `import_files_to_vault` (verifying copy-only — original files remain untouched on disk), `add_to_inbox`, `create_text_asset`, `save_generated_file_asset` (UTF-8 and base64, filename sanitization, payload cap, rollback on DB failure), `create_lesson` / `update_lesson` (including **Props** and linked **Assets**/**Asset Groups**), `update_asset`, and `manage_asset_group` (`ADR-0006` exclusive membership & tag/theme ownership).
     - Taxonomy rules: `create_theme` works explicitly; saving/triaging rejects unknown **Theme** IDs without creating **Themes**; **Tags** reuse case-insensitively and auto-create when new.
     - Autonomous **Inbox** triage & cleanup: `file_inbox_items` single and batch promotion (including `create_group_title`, `allow_unassigned`, and empty-subfolder pruning) and `trash_inbox_items` via `FakeTrashAdapter`.
   - **Subprocess CLI smoke tests**: Spawn the compiled `lesson-vault-mcp` binary in a test harness to verify `--print-config`, `--vault <path>`, `LESSON_VAULT_PATH`, `config.json` `last_vault_path` fallback, clean `stderr` errors on missing/invalid **Vault**, and a live `initialize` → `tools/list` → `get_vault_overview` JSON-RPC exchange over real process `stdio`.

2. **Multi-Process SQLite Concurrency & External DB Watcher Seam (reuses existing `Vault` + `notify` callback seam)**:
   - Open two independent `Vault` handles against the same `vault.db` in `TempDir` and execute concurrent write transactions from parallel threads to verify `PRAGMA busy_timeout` prevents `SQLITE_BUSY` failures and preserves consistency.
   - Test `VaultDbWatcher` using an injected debounce duration + `on_change` callback (matching `InboxWatcher::with_debounce`): verify writes from a second external SQLite connection advance `PRAGMA data_version` and fire a single debounced notification, writes on Cubby's own connection do **not** trigger `on_change`, and retargeting/dropping cleans up without leaking events.

3. **Frontend Live-Refresh Seam (reuses existing `DesktopShellAdapter` + real Rust `Vault` stdio bridge per `ADR-0004`)**:
   - Extend `MockDesktopShellAdapter` with a controllable `onVaultChanged` emitter (matching `onInboxChanged`).
   - Through the mounted Svelte app backed by the real Rust `Vault` stdio bridge, open a **Vault**, commit an external write (e.g., new **Theme**, **Lesson**, or **Asset**) directly against `vault.db`, emit `vault-changed` without window focus, and verify Cubby refreshes its `VaultSnapshot` live and renders the new item cleanly.

### Prior Art in the Codebase

- `InboxWatcher` real `notify` debounce and retargeting tests using injected callbacks and `TempDir`.
- `ThumbnailCache` unit tests isolating macOS Quick Look FFI behind `QuickLookThumbnailer`.
- `Vault` domain tests using `TempDir` and `FakeTrashAdapter`.
- Full-stack frontend live-update tests in `Inbox.test.ts` driving `MockDesktopShellAdapter` events over the real Rust `Vault` stdio bridge.

## Out of Scope

- **Timetable & Bundle MCP tools**: Reading/editing **Schedule Templates**, **Timetable Weeks**, **Slots**, **Unscheduled Trays**, and exporting **Bundles** over MCP are deferred to a future iteration.
- **Permanent top-level deletions & external original trashing**: `delete_asset`, `delete_asset_group`, `delete_lesson`, `delete_theme`, and `trash_original_files` remain GUI-only in **Cubby**.
- **Full-text search indexing in `vault.db`**: Search stays metadata-based in v1; document body reading is on-demand via `inspect_item` rather than adding an FTS5 indexing pipeline and schema migration.
- **HTTP / StreamableHTTP / remote MCP transport**: v1 is strictly local `stdio` transport; remote or enterprise HTTP connectors are out of scope.
- **In-app Settings UI for MCP configuration**: Client setup is handled by `lesson-vault-mcp --print-config` and README documentation rather than adding a new Settings screen to **Cubby**.
- **Multi-Vault switching or Vault creation over MCP**: Each MCP server process stays bound to a single **Vault** for the session.

## Further Notes

- Architectural decision recorded in `ADR-0010` (standalone Rust `stdio` MCP server backed directly by the `Vault` engine with `PRAGMA busy_timeout` and `PRAGMA data_version` live GUI sync); builds on `ADR-0002`, `ADR-0004`, `ADR-0005`, `ADR-0006`, `ADR-0007`, and `ADR-0008`.
- No changes required to `GLOSSARY.md`: every domain concept uses the existing canonical terms (**Vault**, **Theme**, **Tag**, **Lesson**, **Prop**, **Asset**, **Asset Group**, **Inbox**).
- **Manual verification checklist** (for live MCP clients and native macOS Quick Look):
  - Run `lesson-vault-mcp --print-config` and register it in an MCP client (e.g., Gemini CLI, Antigravity, or Claude Desktop).
  - With **Cubby** closed: ask the assistant to search the **Vault**, create a **Lesson** with **Props**, save a generated worksheet as a file-backed **Asset**, and triage sample PDF/image/Office files from `vault/inbox/`.
  - With **Cubby** open side-by-side (unfocused): ask the assistant to save a new **Asset** and file an **Inbox** item, and verify **Cubby** updates live without clicking back into the window and without triggering refresh loops when editing inside **Cubby**.
