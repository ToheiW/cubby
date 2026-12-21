# 03 — iOS Gemini Temporary Preview Replacement, Asset Detail & UI Tests

Status: `resolved`
Blocked by: 01
Spec: `.scratch/replace-asset-file/spec.md`

## Scope
1. **iOS Client Bridge (`ios/Sources/CubbyClient/`):**
   - Wrap new FFI `inspect_asset_replacement` and `replace_asset_file` methods with clean Swift models (`AssetReplacementPreflight`, `ReplaceAssetFileInput`, `ReplaceAssetFileResult`).
2. **Gemini Tool Hint & Preview Save Flow (`ios/Sources/CubbyGemini/`):**
   - Keep **Temporary Previews** always preview-first (`ADR-0018`): add optional `replace_asset_id` parameter to `generate_pdf_asset`, `render_html_to_pdf_asset`, and `save_generated_file_asset` (embedded mobile), storing `suggestedTargetAssetId` on `GeneratedPreviewDraft` / `TemporaryPreviewMaterial` / `TemporaryPreviewVersion` (persisted in `GeminiChatDatabase`).
   - Update Gemini system instructions / tool descriptions so when the teacher asks to revise/remake an existing material, Gemini passes `replace_asset_id` instead of creating duplicate unlinked copies.
   - In `TemporaryPreviewCardView` and `RecentMaterialsSheet`:
     - Keep **Attach to Lesson** / **Save to Vault** (new **Asset**) as defaults.
     - Add **Update existing Asset…** in the `•••` menu.
     - When `suggestedTargetAssetId` is present (or an earlier version of the preview has `savedAssetId`), display a subtle one-tap *"Replace `<Asset Title>`…"* chip/row on the card.
   - Build the reusable target-Asset picker (`ReplaceTargetAssetPickerSheet`) showing **Suggested & this Lesson’s file Assets** at top + search across all file-backed **Assets**, and the shared compact confirmation sheet (`ReplaceAssetFileConfirmSheet`) showing `old → new`, amber multi-**Lesson** warning, quiet **Asset Group** / **Timetable** note, non-blocking other-Asset duplicate note, and contextual prep-reset toggle.
   - On confirmed replacement from a **Temporary Preview**, call `replaceAssetFile`, record `savedAssetId = targetAsset.id` on that preview version, and refresh Vault state.
3. **iPhone Asset Detail (`ios/Sources/CubbyAppCore/Views/LessonDetailView.swift` / `AssetDetailView`):**
   - Add **Replace File** action for file-backed **Assets** via iOS Files / Photos picker → `inspectAssetReplacement` → `ReplaceAssetFileConfirmSheet` → `replaceAssetFile` → reload detail + bust preview/thumbnail caches.
4. **Tests:**
   - Swift Testing suites in `ios/Tests/` covering `CubbyClient` replacement + preflight, Gemini `replace_asset_id` preview targeting & `savedAssetId` persistence, and `AssetDetailStore` replacement.
   - `CubbyAppUITests` coverage on iOS Simulator per `docs/agents/ios-ui-verification.md`.

## Verification
- `scripts/verify-ios.sh --ios-sim`
- Run `CubbyAppUITests` on iOS Simulator per `docs/agents/ios-ui-verification.md`.
