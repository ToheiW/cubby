# 03: Standalone file Asset import and ⌘ Copy vs. Move UX

**What to build:** Enable teachers to drop or pick files directly inside the **Assets** tab (automatically inheriting the active **Theme** and any active **Tag** filters) and give both the **Assets** tab and **Lesson** detail a unified, unmistakable Copy-vs.-Move import experience powered by the **⌘ Command** key. Default drag-and-drop and clicking **Add Files** safely copy files into the **Vault** (preserving the opt-in *"Move originals to Trash?"* toast), while holding **⌘** during drag-and-drop or clicking **Add Files**—or choosing **Move Files into Vault…** from the split button's **▾** menu—copies and verifies each file into the **Vault** first and then moves the verified originals to macOS Trash.

**Blocked by:** 02: Reusable Asset model, Vault migration, and Lessons | Assets Theme tab

**Status:** ready-for-agent

- [ ] Backend provides a read-only native macOS **⌘ Command** modifier query (`is_command_key_pressed`, returning `false` on non-macOS targets) that detects **⌘** even when dragging files from Finder before the app window has focus.
- [ ] Unified file import supports standalone **Assets** (no **Lesson** required, applying active **Theme** and active **Tag** filters) and **Lesson**-scoped imports, with a `move_originals` mode that copies, verifies, and persists each **Asset** before moving verified external originals to macOS Trash (rolling back copied files on database failure and never trashing files inside the **Vault**).
- [ ] Dragging files over either the **Assets** tab or **Lesson** detail shows a live drop overlay that defaults to Copy (*"Drop to copy into Vault"*) and flips dynamically while **⌘** is held to Move (*"⌘ Held — Drop to move into Vault (originals will be moved to macOS Trash)"*), re-checking **⌘** at the moment of drop.
- [ ] Copy imports continue showing the opt-in *"Move originals to Trash?"* toast (working for both standalone **Assets** tab and **Lesson** imports); **⌘** Move imports skip the redundant trash prompt and show clean confirmation feedback.
- [ ] Both the **Assets** tab header and **Lesson** detail use a reusable split **`Add Files | ▾`** button where clicking the primary button copies by default, the **▾** menu offers explicit **Copy Files into Vault…** and **Move Files into Vault… (originals → Trash)** options, and holding **⌘** flips the primary button live to amber **`⌘ Move Files`**.
- [ ] Rust (`Vault` + `FakeTrashAdapter`) and frontend (`App` + `InMemoryVaultAdapter` with controllable `isCommandKeyPressed`) tests verify Copy vs. Move behavior, rollback safety, active **Theme**/**Tag** inheritance, live **⌘** button flip, and live drag-and-drop overlay switching.
