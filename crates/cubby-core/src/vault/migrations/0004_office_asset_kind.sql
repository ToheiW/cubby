-- Migration 0004: Office Document Asset Kind (ADR-0007)
-- Rebuilds assets table to allow 'office' as a file-backed AssetKind and backfills
-- existing 'other' rows matching the six Microsoft Office formats (.docx, .doc, .pptx, .ppt, .xlsx, .xls).
-- Executed with PRAGMA foreign_keys = OFF outside this transaction and verified with PRAGMA foreign_key_check afterward.

CREATE TABLE assets_v4 (
    id TEXT PRIMARY KEY,
    title TEXT NOT NULL,
    notes_markdown TEXT NOT NULL DEFAULT '',
    filename TEXT,
    relative_path TEXT,
    mime_type TEXT NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('image', 'pdf', 'office', 'audio', 'text', 'other')),
    size_bytes INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    group_id TEXT REFERENCES asset_groups(id) ON DELETE SET NULL,
    group_sort_order INTEGER NOT NULL DEFAULT 0,
    CHECK (
        (kind = 'text' AND filename IS NULL AND relative_path IS NULL)
        OR (kind IN ('image', 'pdf', 'office', 'audio', 'other') AND filename IS NOT NULL AND relative_path IS NOT NULL)
    )
);

INSERT INTO assets_v4 (
    id,
    title,
    notes_markdown,
    filename,
    relative_path,
    mime_type,
    kind,
    size_bytes,
    created_at,
    updated_at,
    group_id,
    group_sort_order
)
SELECT
    id,
    title,
    notes_markdown,
    filename,
    relative_path,
    mime_type,
    CASE
        WHEN kind = 'other' AND (
            mime_type IN (
                'application/msword',
                'application/vnd.openxmlformats-officedocument.wordprocessingml.document',
                'application/vnd.ms-powerpoint',
                'application/vnd.openxmlformats-officedocument.presentationml.presentation',
                'application/vnd.ms-excel',
                'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet'
            )
            OR LOWER(COALESCE(filename, '')) LIKE '_%.docx'
            OR LOWER(COALESCE(filename, '')) LIKE '_%.doc'
            OR LOWER(COALESCE(filename, '')) LIKE '_%.pptx'
            OR LOWER(COALESCE(filename, '')) LIKE '_%.ppt'
            OR LOWER(COALESCE(filename, '')) LIKE '_%.xlsx'
            OR LOWER(COALESCE(filename, '')) LIKE '_%.xls'
        ) THEN 'office'
        ELSE kind
    END,
    size_bytes,
    created_at,
    updated_at,
    group_id,
    group_sort_order
FROM assets;

DROP TABLE assets;
ALTER TABLE assets_v4 RENAME TO assets;

CREATE INDEX IF NOT EXISTS idx_assets_kind ON assets(kind);
CREATE INDEX IF NOT EXISTS idx_assets_group_id ON assets(group_id, group_sort_order, created_at);
