# Lesson Asset & Prep Vault — MVP Specification

## 1. Overview
A local-first, offline macOS desktop application for organizing teaching materials by lesson and unit. It bundles digital assets (images, flashcards, craft templates, PDFs), written aims/notes, and physical prop checklists into a single "Lesson Card," and exports a full week's worth of materials as a clean, print-ready `.zip` archive that can be dragged straight into WeChat and opened on a school computer.

## 2. Target Platform & Tech Stack
* **Platform:** macOS (offline-first, runs locally on MacBook)
* **Framework:** Tauri v2 (Rust backend + TypeScript frontend)
* **Frontend:** Svelte 5 (Runes) + TypeScript + Tailwind CSS (standard CSS Grid & native drag-and-drop; no canvas library needed)
* **Database:** Local SQLite (bundled via Rust, e.g., `rusqlite` or `sqlx`)
* **ZIP Archiving:** Native Rust archiving (e.g., `zip` crate) for fast, clean compression without macOS metadata clutter
* **File Storage:** Managed local vault folder (`~/LessonVault/`)

## 3. System Architecture (3-Tier Tauri Pattern)
The app follows a strict unidirectional 3-tier architecture separating reactive Svelte 5 UI state, typed Tauri IPC boundaries, and Rust persistence/filesystem logic. Because this app manages real local files and `.zip` exports alongside metadata, the backend splits cleanly into a **Database Layer** (`db/`) and a **Vault & Archive Layer** (`storage/`).

```text
┌─────────────────────────────────────────────────────────────────────────┐
│ FRONTEND · SVELTE 5 / TS                                                │
│                                                                         │
│  [ Svelte UI ]  <───>  [ Domain Stores ]  ───>  [ Frontend Adapter ]    │
│  UnitGridView.svelte   units.svelte.ts          vaultAdapter.ts         │
│  LessonCardView.svelte lessons.svelte.ts        (typed invoke() +       │
│  BundleExportModal     exportQueue.svelte.ts     convertFileSrc())      │
│       ▲                                                 │      ▲        │
│       └──────────────── reactive state ─────────────────┘      │        │
└─────────────────────────────────────────────────────────┼──────┼────────┘
                                                          ▼      │
┌─────────────────────────────────────────────────────────────────────────┐
│ BRIDGE · TAURI IPC & ASSET PROTOCOL                                     │
│                                                                         │
│  [ Tauri IPC Bridge ]  (`src-tauri/src/lib.rs`)                         │
│  • Command handler registry (`tauri::generate_handler![]`)              │
│  • Managed `AppState` (SQLite connection + `~/LessonVault` root path)   │
│  • Asset protocol (`asset://`) scoped to `~/LessonVault/` for previews  │
└─────────────────────────────────────────────────────────┼──────▲────────┘
                                                          ▼      │
┌─────────────────────────────────────────────────────────────────────────┐
│ BACKEND · RUST / SQLITE / LOCAL VAULT                                   │
│                                                                         │
│                     [ Rust Commands ] (`commands/`)                     │
│                     units.rs · lessons.rs · assets.rs · export.rs       │
│                             │                    │                      │
│                             ▼                    ▼                      │
│              [ Database Layer ] (`db/`)    [ Vault & Archive ] (`fs/`)  │
│              units.rs · lessons.rs         vault_fs.rs · zip_exporter.rs│
│              assets.rs                            │                     │
│                     │                             ▼                     │
│                     ▼                      [ Managed Vault ]            │
│              [ SQLite ] (`vault.db`)       ~/LessonVault/lessons/<id>/  │
│                                            + Week_Prep_YYYY-MM-DD.zip   │
└─────────────────────────────────────────────────────────────────────────┘
```

### Layer Responsibilities
1. **Frontend (`src/`):**
   * **Svelte UI Components:** Pure presentation and user events (`UnitGridView.svelte`, `LessonCardView.svelte`, `BundleExportModal.svelte`). Never call Tauri `invoke()` directly.
   * **Domain Stores (`stores/*.svelte.ts`):** Svelte 5 rune-based state containers (`units.svelte.ts`, `lessons.svelte.ts`, `exportQueue.svelte.ts`) that manage optimistic UI updates, search/unit filtering, and weekly export selection state.
   * **Frontend Adapter (`lib/vaultAdapter.ts`):** Single typed boundary wrapping Tauri `invoke()` calls, drag-and-drop file path events, and `convertFileSrc()` for rendering local image/PDF thumbnails directly via the Tauri asset protocol.
2. **Bridge (`src-tauri/src/lib.rs`):**
   * Initializes SQLite migrations and ensures `~/LessonVault/` exists on startup.
   * Registers all IPC commands and exposes the local vault folder safely to the webview via Tauri's asset protocol.
3. **Backend (`src-tauri/src/`):**
   * **Rust Commands (`commands/`):** Thin orchestration layer that validates inputs, coordinates multi-step operations (e.g., copying a dropped file to disk *before* inserting its row in SQLite), and maps Rust errors to serializable frontend errors.
   * **Database Layer (`db/`):** Pure SQLite queries for `units`, `lessons`, `props`, and `assets` stored in `vault.db`.
   * **Vault & Archive Layer (`storage/`):**
     * `vault_fs.rs`: Copies dropped assets into `~/LessonVault/lessons/<lesson-id>/`, calculates file sizes, and cleans up orphaned files when assets/lessons are deleted.
     * `zip_exporter.rs`: Generates `00_Weekly_Prop_Checklist.html`, sanitizes filenames for Windows school PCs, writes a clean `.zip` archive (no `__MACOSX` or `.DS_Store`), and triggers "Reveal in Finder."

## 4. File & Data Architecture
* **Managed Vault Pattern:** When a user drags files into a Lesson Card, `commands/assets.rs` delegates to `storage/vault_fs.rs` to copy them into `~/LessonVault/lessons/<lesson-id>/`, then records the metadata in `vault.db`.
* **Why:** Prevents broken links if original files are moved/renamed in Finder, keeps all assets 100% readable outside the app, and guarantees reliable `.zip` bundling.
* **Future AI Readiness:** Keeping lesson metadata, aims, tags, and prop lists in clean SQLite tables allows plugging in local/cloud AI later (e.g., auto-tagging, activity suggestions, or flashcard generation) without refactoring storage.

### High-Level SQLite Schema (`vault.db`)
* `units` (`id`, `name`, `color`, `sort_order`)
* `lessons` (`id`, `unit_id`, `title`, `aims_markdown`, `cover_asset_id`, `created_at`, `updated_at`)
* `props` (`id`, `lesson_id`, `label`, `is_checked`, `sort_order`)
* `assets` (`id`, `lesson_id`, `filename`, `relative_path`, `mime_type`, `file_size`, `created_at`)

## 5. Core MVP Features (v1)

### 1. Visual Unit Grid (Main View)
* **Left Sidebar:** List of Units/Themes (e.g., *The Senses*, *Weather & Seasons*, *Patterns*, *Transport*, *Water*) for instant filtering.
* **Main Area:** Visual card grid displaying lessons within the selected unit. Each card shows a thumbnail (auto-picked from the lesson's first image/PDF), title, and unit/material tags.
* **Top Bar:** Fast search input and grid/list view toggle.

### 2. The Lesson Card (Detail View)
* **Header:** Editable lesson title and Unit/Theme tag selector.
* **Learning Aims & Notes:** Clean Markdown editor for lesson aims, teaching notes, and activity instructions.
* **Physical Props Checklist:** Quick-add checklist for classroom items (e.g., tambourine, bongo drums, blindfolds, orange paper).
* **Drag-and-Drop Asset Zone:** Drop PDFs, images, audio clips, or craft templates directly into the card. Displays file thumbnails/icons with quick preview and delete actions.

### 3. "Bundle Week" ZIP Exporter (WeChat & School PC Ready)
* **Selection Drawer/Modal:** Check off 3–5 Lesson Cards for the upcoming week, with a live **estimated total file size** indicator (helpful for staying comfortably under WeChat file-transfer limits).
* **One-Click ZIP Export:** Generates a single `.zip` archive (e.g., `Week_Prep_YYYY-MM-DD.zip`) and offers a **"Reveal in Finder"** action so it can be dragged directly into WeChat.
* **School Computer / Printing Friendly Details:**
  * **Clean Cross-Platform Archive:** Rust generates the `.zip` directly without macOS junk (`__MACOSX/`, `.DS_Store`) and sanitizes filenames (stripping Windows-invalid characters like `:`, `?`, `*`, `<`, `>`, `|`) so unzipping on a Windows school PC never errors.
  * **Print-Ready Prop Sheet:** Auto-generates `00_Weekly_Prop_Checklist.html` (or `.pdf`) instead of raw Markdown so it opens cleanly in any school browser/PDF viewer and prints immediately.
* **Archive Structure:**
  ```text
  Week_Prep_YYYY-MM-DD.zip
  ├── 00_Weekly_Prop_Checklist.html
  ├── 01_Sound_and_Listening_Game/
  │   ├── worksheet.pdf
  │   ├── audio_clip.mp3
  │   └── flashcards.png
  └── 02_Touch_and_Textures/
      └── ...
  ```

## 6. UI & Visual Reference
Refer to the generated UI mockups (`watermarked_img_4108331859281669756.jpg`, left panels) and architecture sketch (`watermarked_img_129222375868302937.jpg`, left page):
* **Style:** Modern native macOS aesthetic—dark left sidebar, clean white/light-gray main workspace, tactile cards with rounded corners, and crisp typography.
* **Screen 1 (Visual Unit Grid):** Dark sidebar for Units & Themes, top search bar, 3-column visual thumbnail grid of Lesson Cards.
* **Screen 2 (The Lesson Card + Exporter):** Split layout with Lesson Card details (Aims, Props checklist, Drag & Drop Asset Zone) and the Bundle Week Exporter panel with checkboxes, a live size indicator, and a primary **"Export Week's ZIP (for WeChat)"** button.

## 7. Explicitly Cut from v1
* Calendar scheduling or timetable views.
* In-app PDF editing or flashcard layout generation.
* AI features (deferred to v2+).