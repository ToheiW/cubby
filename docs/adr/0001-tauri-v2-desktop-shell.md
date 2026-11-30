# Use Tauri v2 as the desktop shell

Lesson Asset & Prep Vault is a single-user, offline macOS desktop app whose UI centers on visual card grids, drag-and-drop, Markdown notes, and local media/PDF previews, paired with SQLite persistence and clean cross-platform `.zip` generation. We chose Tauri v2 (Rust backend + web frontend in macOS WKWebView) over a pure-Rust GUI (`iced`, `egui`, `GPUI`) and native SwiftUI because web tech delivers rich previews and tactile grid layouts much faster while keeping all database, vault filesystem, and archiving logic in Rust.
