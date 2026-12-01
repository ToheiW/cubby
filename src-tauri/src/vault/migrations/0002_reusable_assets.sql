-- Migration 0002: Standalone Reusable Assets (ADR-0003)
-- Rebuilds assets table to support standalone file and text-only Assets,
-- and introduces many-to-many join tables: lesson_assets, asset_themes, asset_tags.
-- Executed with PRAGMA foreign_keys = OFF outside this transaction and verified with PRAGMA foreign_key_check afterward.

CREATE TEMP TABLE _legacy_asset_lessons (
    asset_id TEXT NOT NULL,
    lesson_id TEXT NOT NULL,
    sort_order INTEGER NOT NULL,
    created_at TEXT NOT NULL
);

INSERT INTO _legacy_asset_lessons (asset_id, lesson_id, sort_order, created_at)
SELECT
    id,
    lesson_id,
    ROW_NUMBER() OVER (PARTITION BY lesson_id ORDER BY created_at ASC, rowid ASC) - 1,
    created_at
FROM assets;

CREATE TABLE assets_v2 (
    id TEXT PRIMARY KEY,
    title TEXT NOT NULL,
    notes_markdown TEXT NOT NULL DEFAULT '',
    filename TEXT,
    relative_path TEXT,
    mime_type TEXT NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('image', 'pdf', 'audio', 'text', 'other')),
    size_bytes INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    CHECK (
        (kind = 'text' AND filename IS NULL AND relative_path IS NULL)
        OR (kind IN ('image', 'pdf', 'audio', 'other') AND filename IS NOT NULL AND relative_path IS NOT NULL)
    )
);

INSERT INTO assets_v2 (
    id,
    title,
    notes_markdown,
    filename,
    relative_path,
    mime_type,
    kind,
    size_bytes,
    created_at,
    updated_at
)
SELECT
    id,
    filename,
    '',
    filename,
    relative_path,
    mime_type,
    kind,
    size_bytes,
    created_at,
    created_at
FROM assets;

DROP TABLE assets;
ALTER TABLE assets_v2 RENAME TO assets;

CREATE TABLE lesson_assets (
    lesson_id TEXT NOT NULL REFERENCES lessons(id) ON DELETE CASCADE,
    asset_id TEXT NOT NULL REFERENCES assets(id) ON DELETE CASCADE,
    sort_order INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL,
    PRIMARY KEY (lesson_id, asset_id)
);

CREATE TABLE asset_themes (
    asset_id TEXT NOT NULL REFERENCES assets(id) ON DELETE CASCADE,
    theme_id TEXT NOT NULL REFERENCES themes(id) ON DELETE CASCADE,
    PRIMARY KEY (asset_id, theme_id)
);

CREATE TABLE asset_tags (
    asset_id TEXT NOT NULL REFERENCES assets(id) ON DELETE CASCADE,
    tag_id TEXT NOT NULL REFERENCES tags(id) ON DELETE CASCADE,
    PRIMARY KEY (asset_id, tag_id)
);

INSERT INTO lesson_assets (lesson_id, asset_id, sort_order, created_at)
SELECT lesson_id, asset_id, sort_order, created_at
FROM _legacy_asset_lessons;

INSERT OR IGNORE INTO asset_themes (asset_id, theme_id)
SELECT lal.asset_id, lt.theme_id
FROM _legacy_asset_lessons lal
INNER JOIN lesson_themes lt ON lt.lesson_id = lal.lesson_id;

DROP TABLE _legacy_asset_lessons;

CREATE INDEX IF NOT EXISTS idx_lesson_assets_asset_id ON lesson_assets(asset_id);
CREATE INDEX IF NOT EXISTS idx_lesson_assets_lesson_sort ON lesson_assets(lesson_id, sort_order, created_at);
CREATE INDEX IF NOT EXISTS idx_asset_themes_theme_id ON asset_themes(theme_id);
CREATE INDEX IF NOT EXISTS idx_asset_tags_tag_id ON asset_tags(tag_id);
CREATE INDEX IF NOT EXISTS idx_assets_kind ON assets(kind);
