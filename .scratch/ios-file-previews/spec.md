# Lazy file previews on iPhone

Status: resolved

## Problem Statement

When several worksheets have similar titles or arrive in the Inbox with opaque filenames, a teacher has to open them one at a time to find the right one. On an iPhone, a small image can identify a familiar layout even when the text is too small to read. The teacher still needs room for titles and classroom actions. On the laptop, attempting to preview every file at load time has already caused problems. Opening a large Library on the phone must never trigger that work.

## Solution

Show a thumbnail where the file icon appears today. Use the existing Lesson and Asset Group covers in the Library. Give incoming files more space in the Inbox and show the complete first page, slide or image in Asset Detail. Keep full-screen Quick Look one tap away for reading. Generate previews offline only when they become visible and reuse them on later visits.

## User Stories

1. As a teacher, I want to recognise a worksheet by its layout so that I can distinguish similarly named Assets.
2. As a teacher, I want titles and metadata alongside thumbnails so that I can confirm my choice without opening it.
3. As a teacher, I want to recognise a Lesson by its existing cover so that I can find it quickly in the Library.
4. As a teacher, I want to see the cover of a collapsed Asset Group so that I can identify it before expanding it.
5. As a teacher, I want to tap a Library thumbnail to open Quick Look so that I can read the original immediately.
6. As a teacher, I want to tap the title to open Asset Detail so that I can edit the Asset without opening its file.
7. As a teacher, I want compact thumbnails for linked Assets in Lesson Detail so that I can scan my teaching materials during class.
8. As a teacher, I want larger Inbox thumbnails so that I can identify incoming files even when their names are meaningless.
9. As a teacher, I want filing and trash controls beside each Inbox entry so that I can act on the file I just recognised.
10. As a teacher, I want an uncropped preview in Asset Detail so that I can check the whole page before printing.
11. As a teacher, I want Print and Already Made close to the preview so that I can record preparation without hunting for controls.
12. As a teacher, I want wide flashcards and landscape slides to retain their edges so that important visual clues remain visible.
13. As a teacher, I want white pages to have visible edges in both appearance modes so that I can see their shape.
14. As a teacher, I want previews for Word, PowerPoint and Excel documents so that I can find Office Assets alongside PDFs and images.
15. As a teacher, I want to see a saved Office preview when native rendering fails so that I can still recognise the document.
16. As a teacher, I want a file extension badge when a preview fails so that I can identify the format and still try Quick Look.
17. As a teacher, I want audio playback to remain one tap away so that I can start a song during class.
18. As a teacher, I want missing files and text-only Assets to remain identifiable so that I understand which actions are available.
19. As a teacher, I want the Library to open without previewing thousands of unseen files so that I can start teaching immediately.
20. As a teacher, I want fast scrolling to prioritise the rows I stop on so that skipped items never hold up my selection.
21. As a teacher, I want previews to work offline and survive app restarts so that I can use them without Wi-Fi or my Mac.
22. As a teacher, I want changed files to get fresh previews so that I can recognise the current version.
23. As a teacher, I want the phone to limit preview storage so that old thumbnails do not crowd out teaching files.
24. As a VoiceOver user, I want distinct labels for previewing and opening details so that I can choose the correct action.

## Implementation Decisions

### Layout and actions

| Surface | Preview | Behaviour |
| --- | --- | --- |
| Library Assets, including expanded group members | 56 × 72 pt | Tap thumbnail for Quick Look and title or metadata for Asset Detail. Remove the redundant eye button. Retain title, kind, Theme and Already Made where currently shown. |
| Library Lessons and Asset Groups | 56 × 72 pt | Use the existing cover. Tapping it performs the existing row action. Preserve disclosure and print controls. |
| Lesson Detail | Compact, target 44 × 56 pt | Show linked Assets including group members. Preserve the current one-tap preview or playback action and missing indicators. |
| Inbox | 80 × 100 pt | Show beside the suggested title, filename and size. Tap for Quick Look. Remove the eye button. Keep File as Asset and Trash underneath. |
| Asset Detail | Available width, up to 40% of screen height | Fit the whole image, first page or first slide. Tap anywhere for Quick Look. Put Print when eligible and Already Made immediately below. Preserve existing print eligibility. |

- Reserve stable space during loading. Use a neutral background and fine border in light and dark mode. Fit documents and presentations without cropping. Fill image thumbnails only when aspect ratios are close. Fit significantly wider or taller images. Always fit the whole image in Asset Detail.
- Keep audio icons and playback controls. Skip generation and the large detail area for audio, missing files and text-only Assets. Preserve existing note access. Give interactive thumbnails accessible action labels including the title and at least a 44 × 44 pt hit area.
- Use the Rust-selected local cover path, including automatic covers without an explicit cover Asset ID. A missing sibling must not hide a valid cover. Use the existing Lesson or Asset Group symbol when no cover is available.

### Loading and rendering

- Share one thumbnail service across the included SwiftUI views. Request content only for visible rows and an open detail preview. Creating a view, loading a list, launching the app or completing sync must never schedule collection-wide preview work. No offscreen file validation, freshness probes, archive reads, decoding or generation for thumbnails.
- Cancel queued requests when their last visible consumer leaves. Coalesce identical requests, bound concurrent work and cancel obsolete rendering where supported. Ignore late results for recycled rows. Keep file access, archive extraction and rendering off the main actor. Update presentation state on the main actor.
- Reuse the existing Quick Look validation rules for the private Vault before reading files or serving cached content. Reject directories, missing files and paths or symlinks escaping the Vault. Preserve the original extension. Keep the Share Extension unchanged.
- Request native content thumbnails with Quick Look Thumbnailing for images, PDFs and Office documents, including DOC, DOCX, PPT, PPTX, XLS and XLSX. Prefer the first page, slide or worksheet where available. Treat a generic system icon as an unavailable content thumbnail.
- If native rendering yields no content for DOCX, PPTX or XLSX, read the embedded preview image if present. Bound archive reads and decoded image size, handle malformed data gracefully and avoid unpacking the entire document. An embedded image is a saved representation and may differ from the current first page.
- Show a file-type icon while loading. After all applicable attempts fail, show a styled icon with an extension badge such as PPTX. Keep the preview action for accessible local files even if thumbnail generation fails. Quick Look opens the original file.

### Cache and privacy

- Follow the macOS precedent in ADR-0007 and the iPhone storage boundaries in ADR-0016. Keep a private, disposable disk cache outside the Vault and App Group. Exclude it from sync. Cap it at 100 MB with least-recently-used eviction. No Vault schema or sync protocol changes.
- Reuse results across launches. Identify renditions by validated path, modification time, byte size and target pixel size. Check freshness only on demand. Invalidate stale results when the source changes. Do not display cached content for a removed file.
- Remember failed generation for the unchanged file version after all applicable fallback attempts. Retry after a file change. Cancellation is not a generation failure.

## Testing Decisions

Test what a teacher can see or do and what work reaches the OS. Avoid assertions about SwiftUI view structure, internal queues and cache filenames.

- Follow the existing Library and Calendar, Timetable and Lesson Detail, and Audio Quick Look and Cross Tab suites. Use parallel Swift Testing struct suites with per-test temporary directories, the real three-slice CubbyCore framework and the real client. Exercise the app environment and stores with real Vault and Inbox data.
- Introduce one thin Sendable port for native thumbnail generation, following the audio playback port precedent. Use a controllable renderer to observe requests, delay completion or return no content. Exercise real file validation, Office extraction, caching and Rust cover selection. Use XCTest only for app UI tests and performance metrics.
- **Large Library regression** — With 2,000 eligible files and six visible, only those six may initiate thumbnail work. Verify no preview work for collapsed members or offscreen rows at launch, list load or sync. Check thumbnail-specific filesystem activity with a device trace as well as renderer requests. Scroll rapidly, pause and verify no backlog for skipped rows or stale images on reused rows.
- **Reuse and recovery** — Show the same rendition twice concurrently, revisit it and relaunch offline. Verify reuse, refresh after replacement, retry after cancellation, suppression of repeated failures, and recovery after a failed file changes. Exceed 100 MB and verify least-recently-used eviction and regeneration on demand.
- **Content and privacy** — Exercise native success, generic icons, embedded Office previews, absent or corrupt previews, legacy Office files, unreadable documents, removed files, directories and escaping symlinks. Verify valid covers survive missing siblings. Check representative Office documents on an iPhone with native rendering enabled.
- **Interaction and layout** — Verify distinct thumbnail and title taps, cover actions, Inbox filing and trash, playback, print eligibility and Already Made. Check portrait worksheets, landscape slides, wide flashcards and white pages in both appearance modes, with larger text and VoiceOver. Confirm the detail height cap and absence of empty preview space for ineligible Assets.

## Out of Scope

- Changes to the Timetable, Prep Checklist, desktop app or Share Extension.
- Search and Gemini result thumbnails pending a separate scope decision.
- Grid browsing, new cover selection rules, background pre-generation, Mac-generated previews transferred during sync, cloud conversion and changes to full-screen document rendering.

## Further Notes

The 44 × 56 pt Lesson Detail size is a starting target for the agreed compact layout. Verify it on a small iPhone. Office thumbnail availability varies by document and OS. Successful full-screen Quick Look and successful thumbnail generation are independent outcomes.

All five implementation tickets are resolved. See [iPhone preview verification](device-checks.md) for remaining physical-device checks.
