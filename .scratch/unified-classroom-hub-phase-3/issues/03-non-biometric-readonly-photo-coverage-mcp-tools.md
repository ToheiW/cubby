# 03: Non-Biometric Read-Only Photo Coverage MCP Tools (Desktop & iOS Embedded Gemini)

**What to build:** Expose strictly non-biometric, read-only **Photo Activity** and **Semester** photo-report coverage gap summaries across both desktop stdio MCP and iPhone's embedded **Gemini** (`McpMode::EmbeddedMobile`), letting teachers ask questions like *"Who still needs IB or Art photos this semester?"* or *"Which children were missed in Leaf Rubbings?"* while keeping all child photo files, images, biometric fields, and Photo Coverage mutations completely off MCP.

**Blocked by:** None (can start immediately once Phase 1 and Phase 2 are merged)

**Status:** resolved

- [x] **Overview summary extension:** Extend `get_vault_overview` and `vault://overview` with a lightweight non-biometric `photo_coverage` summary for the active **Class** and active **Semester** (active **Semester** name, **Photo Activity** count, **Unassigned** photo count, and **Semester** photo report `ready` / `done` counts).
- [x] **Strictly read-only non-biometric MCP tools:** Add two tools marked `readOnlyHint: true, destructiveHint: false` on both `LocalDesktop` and `EmbeddedMobile` modes:
  - `list_photo_activities`: accepts optional `semester_id` / `category` and returns activity IDs, names, dates, categories, manual `photo_count` coverage summaries, and names of missing (`photo_count == 0`) **Students**.
  - `get_semester_photo_report_summary`: accepts optional `semester_id` and returns per-**Student** category selection/availability counts (*English*, *IB*, *Art*), `ready` / `done` status flags, and missing categories.
- [x] **Strict biometric & media exclusion guardrail:** Ensure MCP schemas, tool responses, resources, and `get_vault_overview` never expose photo file paths, filenames, URLs, base64 images, `face_consent`, face bounding boxes, **Photo Tags**, **Reference Gallery** pointers, face rejections/dismissals, `FaceCache` state, or any Photo Coverage create/update/delete tools.
- [x] **iPhone embedded Gemini UX labels:** Add clear, human-readable activity pill labels in `GeminiMCPHost` for the two read-only Photo Coverage tools so mobile chat tool execution displays cleanly with zero confirmation friction (since both tools are strictly read-only).
- [x] **Verification:** Rust MCP tests (`LocalDesktop` and `EmbeddedMobile`) pass via `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer cargo test`, asserting accurate coverage/gap summaries and complete absence of photo paths, image data, biometric fields, and Photo Coverage mutation tools; iOS `GeminiMCPHost` Swift Testing (`@Test`) tests pass via `scripts/verify-ios.sh --ios-sim`.

## Comments

- Merged to `feat/unified-classroom-hub-phase-3` in `81b0b13` and hardened by post-review fixes in `d87b1c0`.
