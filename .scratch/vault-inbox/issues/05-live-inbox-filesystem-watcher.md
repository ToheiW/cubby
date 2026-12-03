# 05: Live `vault/inbox/` filesystem watcher

**What to build:** Watch the active **Vault**'s `vault/inbox/` folder live on disk so files saved from browsers or other apps, folders copied in Finder, or external renames and deletions automatically update the **Inbox** sidebar badge and Split-Triage queue in real time—debounced smoothly so large nested folder copies settle cleanly without UI thrashing.

**Blocked by:** 01: Inbox scanning, sidebar badge & Split-Triage shell

**Status:** resolved

- [x] Opening or creating a **Vault** automatically starts a recursive OS filesystem watcher on that **Vault**'s `vault/inbox/` directory.
- [x] Switching to a different **Vault** stops watching the previous **Vault**'s `vault/inbox/` and immediately starts watching the newly opened **Vault**'s `vault/inbox/`.
- [x] Rapid bursts of filesystem events (such as copying a multi-hundred-file nested `Teachers/` folder into `vault/inbox/`) are debounced into a single settled change notification rather than flooding snapshot refreshes.
- [x] `DesktopShellAdapter` exposes an **Inbox** change subscription (`onInboxChanged`), and the frontend store subscribes on mount to refresh the **Vault** snapshot automatically when changes arrive while a **Vault** is active.
- [x] Files externally added to, renamed within, or removed from `vault/inbox/` appear or disappear in the **Inbox** sidebar count badge and Split-Triage queue automatically without requiring manual refresh or window refocus; if the currently previewed file disappears externally, selection advances cleanly to the next remaining item (or empty state).
- [x] Watcher lifecycle handles errors gracefully (such as temporary directory removal) without crashing the app, with existing Vault-open and window-focus rescans remaining intact as fallback.
- [x] Verified with a real debounced Rust watcher integration test against `TempDir` (testing burst writes, external deletes, and retargeting across directories) and full-stack frontend tests driven through `MockDesktopShellAdapter`'s `onInboxChanged` emitter.

## Comments

- Resolved on integration branch `feat/vault-inbox` (commit `143c6fc`, merged in `abbd2ba`; code-review refinements in `7001659`).
