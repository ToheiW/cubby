# 02: Persistent thumbnail caching

**What to build:** Reuse offline thumbnails after relaunch and refresh changed files. Follow the parent iOS file previews spec.

**Blocked by:** 01 Lazy Library thumbnails

**Status:** ready-for-agent

- [ ] Limit private disk cache to 100 MB with LRU eviction.
- [ ] Check only visible files, suppress repeated failures and retry after changes.
- [ ] Verify reuse, invalidation, privacy, cancellation and eviction.
