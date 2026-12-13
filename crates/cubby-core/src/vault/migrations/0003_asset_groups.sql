-- Migration 0003: Flat Exclusive Asset Groups (ADR-0006)
-- Adds asset_groups, asset_group_themes, asset_group_tags, lesson_asset_groups,
-- and nullable group_id + group_sort_order columns on assets.
-- Executed with PRAGMA foreign_keys = OFF outside this transaction and verified with PRAGMA foreign_key_check afterward.

CREATE TABLE asset_groups (
    id TEXT PRIMARY KEY,
    title TEXT NOT NULL,
    notes_markdown TEXT NOT NULL DEFAULT '',
    cover_asset_id TEXT REFERENCES assets(id) ON DELETE SET NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE asset_group_themes (
    group_id TEXT NOT NULL REFERENCES asset_groups(id) ON DELETE CASCADE,
    theme_id TEXT NOT NULL REFERENCES themes(id) ON DELETE CASCADE,
    PRIMARY KEY (group_id, theme_id)
);

CREATE TABLE asset_group_tags (
    group_id TEXT NOT NULL REFERENCES asset_groups(id) ON DELETE CASCADE,
    tag_id TEXT NOT NULL REFERENCES tags(id) ON DELETE CASCADE,
    PRIMARY KEY (group_id, tag_id)
);

CREATE TABLE lesson_asset_groups (
    lesson_id TEXT NOT NULL REFERENCES lessons(id) ON DELETE CASCADE,
    group_id TEXT NOT NULL REFERENCES asset_groups(id) ON DELETE CASCADE,
    sort_order INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL,
    PRIMARY KEY (lesson_id, group_id)
);

ALTER TABLE assets ADD COLUMN group_id TEXT REFERENCES asset_groups(id) ON DELETE SET NULL;
ALTER TABLE assets ADD COLUMN group_sort_order INTEGER NOT NULL DEFAULT 0;

CREATE INDEX IF NOT EXISTS idx_assets_group_id ON assets(group_id, group_sort_order, created_at);
CREATE INDEX IF NOT EXISTS idx_asset_group_themes_theme_id ON asset_group_themes(theme_id);
CREATE INDEX IF NOT EXISTS idx_asset_group_tags_tag_id ON asset_group_tags(tag_id);
CREATE INDEX IF NOT EXISTS idx_lesson_asset_groups_group_id ON lesson_asset_groups(group_id);
CREATE INDEX IF NOT EXISTS idx_lesson_asset_groups_lesson_sort ON lesson_asset_groups(lesson_id, sort_order, created_at);
