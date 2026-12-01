# 04: Migrate Lessons onto Vault with consolidated TempDir tests

**What to build:** Move all **Lesson** persistence, search, filtering, **Theme** assignment, cover-**Asset** selection, and **Asset**-seeded creation (`create_lesson_from_assets`) directly onto `Vault`'s `lessons` submodule so **Lesson** operations run against `Vault` without shallow `Database` forwarding. Consolidate all unique **Lesson** tests onto real `TempDir`-backed **Vaults** using real imported file **Assets** (or text **Assets** where file bytes are irrelevant) and remove **Lesson** code from `db`.

**Blocked by:** 02: Migrate Themes, Props, and Tags onto Vault with consolidated TempDir tests

**Status:** ready-for-agent

- [ ] `LessonSummary`, `LessonDetail`, `ListLessonsInput`, `CreateLessonInput`, `CreateLessonFromAssetsInput`, and `UpdateLessonInput` are defined in `vault`'s `lessons` submodule and re-exported from `vault` with unchanged `serde` and `specta::Type` attributes.
- [ ] All **Lesson** operations (`create_lesson`, `create_lesson_from_assets`, `get_lesson`, `list_lessons`, `update_lesson`, `set_lesson_themes`, `set_lesson_cover_asset`, `delete_lesson`) execute SQL directly on `Vault` in the `lessons` submodule, removing all **Lesson** forwarding methods from `Vault` root.
- [ ] Shared query utilities (`dedup_ids`, `escape_like_pattern`) live in `vault`'s `lessons` submodule and remain accessible to `assets`.
- [ ] Deleting a **Lesson** preserves all linked **Assets** on disk and in SQLite per ADR-0003, cascades **Props**, and prunes orphaned **Tags**.
- [ ] All unique **Lesson** invariants (blank title defaulting to `"Untitled Lesson"`, partial `UpdateLessonInput` preserving/clearing `aims_markdown`, 5-field escaped `LIKE` wildcard search for `%`/`_`/`\` and linked **Asset** title/notes search, `create_lesson_from_assets` explicit Unassigned vs **Theme** intersection and **Tag** union, cover-**Asset** visual/ownership validation and fallback on delete, and all `Validation`/`NotFound` error cases) pass against real `TempDir`-backed **Vaults**, creating real file **Assets** via `import_file_assets` (or `create_text_asset`) and deleting redundant happy-path duplicates.
- [ ] Migrated **Lesson** code is deleted from `db`, and all Rust tests pass.
