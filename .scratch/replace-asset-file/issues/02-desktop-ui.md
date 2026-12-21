# 02 — Desktop Replace-File UI, Inbox Triage & Cache Busting

Status: `resolved`
Blocked by: 01
Spec: `.scratch/replace-asset-file/spec.md`

## Scope
1. **Shared Store & Confirmation Modal (`src/lib/components/ReplaceAssetFileModal.svelte`, `src/lib/store/`):**
   - Compact confirmation modal displaying:
     - `old filename (size) → new filename (size)` (plus format change badge if `kind` changes).
     - Amber multi-**Lesson** warning banner listing all affected **Lessons** whenever `affectedLessons.length > 1` (or when replacing from a specific **Lesson** context and another **Lesson** is affected).
     - Quiet context note when the **Asset** belongs to an **Asset Group** or is scheduled on current/future **Timetable Weeks**.
     - Non-blocking heads-up note when `matchingOtherAssets.length > 0`.
     - Pre-checked opt-out checkbox (*"Clear Already Made & reset current/upcoming weeks’ Prep Steps"*) rendered **only** when `alreadyMade || completedPrepWeekStarts.length > 0`.
     - Friendly info state if `isIdenticalToCurrent` (no-op, disables replace submit).
2. **Desktop Asset Inspector (`src/lib/components/AssetInspectorDrawer.svelte` + `src/lib/store/assetInspector.svelte.ts`):**
   - Add **Replace File…** button for file-backed **Assets** (`asset.kind !== 'text'`), using the native file picker (`DesktopShellAdapter`) → `inspectAssetReplacement` → `ReplaceAssetFileModal` → `replaceAssetFile` → refresh snapshot & toast feedback.
3. **Desktop Inbox Triage (`src/lib/components/InboxTriagePanel.svelte` + `src/lib/store/inbox.svelte.ts`):**
   - Add an **Update existing Asset…** action on single-item Inbox triage with a searchable picker of file-backed **Assets** → `inspectAssetReplacement` (from Inbox `relativePath`) → `ReplaceAssetFileModal` → `replaceAssetFile` (moves Inbox item out and refreshes Inbox + Vault snapshot).
4. **PDF & Thumbnail Cache Busting (`src/lib/pdf/pdfRenderer.ts`, `AssetInspectorDrawer.svelte`, etc.):**
   - Include `contentSha256` (or version token) in Desktop PDF renderer / preview URL keys so replacing an **Asset**’s file at the same `relativePath` (locally or after sync) immediately displays the updated pages/thumbnail.

## Verification
- `npm run check`
- `npm test` (including new Rust-backed Vitest tests for `replaceAssetFile`, multi-Lesson warning preflight, prep reset opt-out, Inbox replacement, and PDF cache key invalidation).
