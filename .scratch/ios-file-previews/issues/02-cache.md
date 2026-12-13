# 02: Persistent thumbnail caching

**What to build:** Reuse offline thumbnails after relaunch and refresh changed files. Follow the parent iOS file previews spec.

**Blocked by:** 01 Lazy Library thumbnails

**Status:** resolved

- [x] Limit private disk cache to 100 MB with LRU eviction.
- [x] Check only visible files, suppress repeated failures and retry after changes.
- [x] Verify reuse, invalidation, privacy, cancellation and eviction.

## Comments

Implemented on `codex/ios-file-previews`. See the [device checklist](../device-checks.md) for outstanding hardware and accessibility checks.
