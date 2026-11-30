# 08: Image & pdf.js thumbnails, Cover selection & in-app Quick Preview

**What to build:** Bring the visual teaching **Vault** to life by streaming **Vault** files safely over Tauri's asset protocol to render real image thumbnails and real first-page PDF thumbnails (via `pdf.js`) on both **Asset** tiles and **Lesson** grid cards, automatically picking each **Lesson**'s cover thumbnail with a manual **"Set as Cover"** override, and opening an in-app Quick Preview modal when clicking an **Asset**.

**Blocked by:** 07 (Copy-on-import Assets, duplicate renaming & post-import Trash toast)

**Status:** resolved

- [x] Opening or switching a **Vault** dynamically scopes Tauri's `asset://` protocol to that active **Vault** folder so frontend thumbnails and previews load cleanly for any user-chosen **Vault** location.
- [x] Image **Assets** display real thumbnails directly via the asset protocol, PDF **Assets** render real first-page thumbnails via `pdf.js` (cached in memory per session for smooth scrolling), and audio or other file types show crisp file-type icons.
- [x] Each **Lesson** grid card automatically displays its explicit cover **Asset** if set, falling back automatically to its earliest image or PDF **Asset** (or a clean empty placeholder when none exist).
- [x] Any visual **Asset** (image or PDF) exposes a **"Set as Cover"** action that updates the **Lesson**'s cover thumbnail immediately; deleting the current cover **Asset** cleanly falls back to the next earliest visual **Asset**.
- [x] Clicking an **Asset** opens an in-app Quick Preview modal: a crisp image lightbox for images, an interactive page-navigable `pdf.js` viewer for PDFs, an inline HTML5 audio player for audio clips, and a summary card for other file types — each including **Set as Cover** (when visual), **Open in Default App**, and **Reveal in Finder** actions.
- [x] Rust tests (`db` + `vault`) cover setting/clearing cover **Assets** and delete fallback; Vitest + Testing Library tests cover Cover auto-selection, **"Set as Cover"** updates, and Quick Preview modal interactions across image, PDF, audio, and generic **Assets** (with `pdf.js` renderer stubbed cleanly in jsdom).

## Comments

- Resolved on integration branch `feat/lesson-vault-mvp` (merge commit `0e074c2`).
