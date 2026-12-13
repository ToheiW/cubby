-- 0009_peer_sync.sql
-- Additive peer-to-peer HLC sync schema and atomic write triggers across all 27 domain tables (ADR-0015).

ALTER TABLE assets
    ADD COLUMN content_sha256 TEXT;

CREATE TABLE IF NOT EXISTS sync_meta (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    device_id TEXT NOT NULL,
    vault_id TEXT NOT NULL,
    last_hlc TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS sync_peers (
    peer_device_id TEXT PRIMARY KEY,
    peer_name TEXT NOT NULL,
    last_pulled_seq INTEGER NOT NULL DEFAULT 0,
    last_pushed_seq INTEGER NOT NULL DEFAULT 0,
    last_synced_at TEXT,
    paired_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS sync_control (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    suppress_triggers INTEGER NOT NULL DEFAULT 0 CHECK (suppress_triggers IN (0, 1))
);

CREATE TABLE IF NOT EXISTS sync_row_clock (
    table_name TEXT NOT NULL,
    pk_json TEXT NOT NULL,
    hlc TEXT NOT NULL,
    deleted INTEGER NOT NULL DEFAULT 0 CHECK (deleted IN (0, 1)),
    PRIMARY KEY (table_name, pk_json)
);

CREATE INDEX IF NOT EXISTS idx_sync_row_clock_table_hlc
    ON sync_row_clock (table_name, hlc);

CREATE TABLE IF NOT EXISTS sync_outbox (
    seq INTEGER PRIMARY KEY AUTOINCREMENT,
    table_name TEXT NOT NULL,
    pk_json TEXT NOT NULL,
    op TEXT NOT NULL CHECK (op IN ('insert', 'update', 'delete')),
    row_json TEXT,
    hlc TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_sync_outbox_table_pk
    ON sync_outbox (table_name, pk_json);

CREATE INDEX IF NOT EXISTS idx_sync_outbox_hlc
    ON sync_outbox (hlc);

CREATE TABLE IF NOT EXISTS sync_inbox_manifest (
    relative_path TEXT PRIMARY KEY,
    sha256 TEXT,
    size_bytes INTEGER NOT NULL DEFAULT 0,
    mtime_ms INTEGER NOT NULL DEFAULT 0,
    deleted INTEGER NOT NULL DEFAULT 0 CHECK (deleted IN (0, 1)),
    hlc TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_sync_inbox_manifest_hlc
    ON sync_inbox_manifest (hlc);

INSERT OR IGNORE INTO sync_control (id, suppress_triggers) VALUES (1, 0);

INSERT OR IGNORE INTO sync_meta (id, device_id, vault_id, last_hlc)
SELECT
    1,
    dev_id,
    v_id,
    '0000000000000000-0000-' || dev_id
FROM (
    SELECT
        lower(
            hex(randomblob(4)) || '-' ||
            hex(randomblob(2)) || '-4' ||
            substr(hex(randomblob(2)), 2) || '-' ||
            substr('89ab', 1 + abs(random() % 4), 1) ||
            substr(hex(randomblob(2)), 2) || '-' ||
            hex(randomblob(6))
        ) AS dev_id,
        lower(
            hex(randomblob(4)) || '-' ||
            hex(randomblob(2)) || '-4' ||
            substr(hex(randomblob(2)), 2) || '-' ||
            substr('89ab', 1 + abs(random() % 4), 1) ||
            substr(hex(randomblob(2)), 2) || '-' ||
            hex(randomblob(6))
        ) AS v_id
);

-- Triggers for themes
CREATE TRIGGER IF NOT EXISTS trg_sync_themes_ai
AFTER INSERT ON themes
WHEN (SELECT suppress_triggers FROM sync_control WHERE id = 1) = 0
BEGIN
    UPDATE sync_meta
    SET last_hlc = (
        SELECT CASE
            WHEN now_hex > lower(substr(sync_meta.last_hlc, 1, 16)) THEN
                now_hex || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 18, 4)) < 'ffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 16)) || '-' || printf(
                    '%04x',
                    (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 18, 1))) - 1) * 4096
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 19, 1))) - 1) * 256
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 20, 1))) - 1) * 16
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 21, 1))) - 1)
                    + 1
                ) || '-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 9, 8)) < 'ffffffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 8)) || printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 1, 8)) < 'ffffffff' THEN
                printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '00000000-0000-' || sync_meta.device_id
            ELSE
                'ffffffffffffffff-ffff-' || sync_meta.device_id
        END
        FROM (SELECT printf('%016x', max(0, CAST(ROUND(unixepoch('subsec') * 1000) AS INTEGER))) AS now_hex)
    )
    WHERE id = 1;
    INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
    VALUES ('themes', json_object('id', NEW.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'themes',
        json_object('id', NEW.id),
        'insert',
        json_object('id', NEW.id, 'name', NEW.name, 'icon', NEW.icon, 'color', NEW.color, 'sort_order', NEW.sort_order, 'created_at', NEW.created_at, 'updated_at', NEW.updated_at),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_themes_au
AFTER UPDATE ON themes
WHEN (SELECT suppress_triggers FROM sync_control WHERE id = 1) = 0
BEGIN
    UPDATE sync_meta
    SET last_hlc = (
        SELECT CASE
            WHEN now_hex > lower(substr(sync_meta.last_hlc, 1, 16)) THEN
                now_hex || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 18, 4)) < 'ffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 16)) || '-' || printf(
                    '%04x',
                    (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 18, 1))) - 1) * 4096
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 19, 1))) - 1) * 256
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 20, 1))) - 1) * 16
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 21, 1))) - 1)
                    + 1
                ) || '-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 9, 8)) < 'ffffffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 8)) || printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 1, 8)) < 'ffffffff' THEN
                printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '00000000-0000-' || sync_meta.device_id
            ELSE
                'ffffffffffffffff-ffff-' || sync_meta.device_id
        END
        FROM (SELECT printf('%016x', max(0, CAST(ROUND(unixepoch('subsec') * 1000) AS INTEGER))) AS now_hex)
    )
    WHERE id = 1;
    INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
    VALUES ('themes', json_object('id', NEW.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'themes',
        json_object('id', NEW.id),
        'update',
        json_object('id', NEW.id, 'name', NEW.name, 'icon', NEW.icon, 'color', NEW.color, 'sort_order', NEW.sort_order, 'created_at', NEW.created_at, 'updated_at', NEW.updated_at),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_themes_ad
AFTER DELETE ON themes
WHEN (SELECT suppress_triggers FROM sync_control WHERE id = 1) = 0
BEGIN
    UPDATE sync_meta
    SET last_hlc = (
        SELECT CASE
            WHEN now_hex > lower(substr(sync_meta.last_hlc, 1, 16)) THEN
                now_hex || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 18, 4)) < 'ffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 16)) || '-' || printf(
                    '%04x',
                    (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 18, 1))) - 1) * 4096
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 19, 1))) - 1) * 256
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 20, 1))) - 1) * 16
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 21, 1))) - 1)
                    + 1
                ) || '-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 9, 8)) < 'ffffffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 8)) || printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 1, 8)) < 'ffffffff' THEN
                printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '00000000-0000-' || sync_meta.device_id
            ELSE
                'ffffffffffffffff-ffff-' || sync_meta.device_id
        END
        FROM (SELECT printf('%016x', max(0, CAST(ROUND(unixepoch('subsec') * 1000) AS INTEGER))) AS now_hex)
    )
    WHERE id = 1;
    INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
    VALUES ('themes', json_object('id', OLD.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 1)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'themes',
        json_object('id', OLD.id),
        'delete',
        NULL,
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

-- Triggers for tags
CREATE TRIGGER IF NOT EXISTS trg_sync_tags_ai
AFTER INSERT ON tags
WHEN (SELECT suppress_triggers FROM sync_control WHERE id = 1) = 0
BEGIN
    UPDATE sync_meta
    SET last_hlc = (
        SELECT CASE
            WHEN now_hex > lower(substr(sync_meta.last_hlc, 1, 16)) THEN
                now_hex || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 18, 4)) < 'ffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 16)) || '-' || printf(
                    '%04x',
                    (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 18, 1))) - 1) * 4096
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 19, 1))) - 1) * 256
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 20, 1))) - 1) * 16
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 21, 1))) - 1)
                    + 1
                ) || '-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 9, 8)) < 'ffffffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 8)) || printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 1, 8)) < 'ffffffff' THEN
                printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '00000000-0000-' || sync_meta.device_id
            ELSE
                'ffffffffffffffff-ffff-' || sync_meta.device_id
        END
        FROM (SELECT printf('%016x', max(0, CAST(ROUND(unixepoch('subsec') * 1000) AS INTEGER))) AS now_hex)
    )
    WHERE id = 1;
    INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
    VALUES ('tags', json_object('id', NEW.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'tags',
        json_object('id', NEW.id),
        'insert',
        json_object('id', NEW.id, 'name', NEW.name, 'created_at', NEW.created_at),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_tags_au
AFTER UPDATE ON tags
WHEN (SELECT suppress_triggers FROM sync_control WHERE id = 1) = 0
BEGIN
    UPDATE sync_meta
    SET last_hlc = (
        SELECT CASE
            WHEN now_hex > lower(substr(sync_meta.last_hlc, 1, 16)) THEN
                now_hex || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 18, 4)) < 'ffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 16)) || '-' || printf(
                    '%04x',
                    (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 18, 1))) - 1) * 4096
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 19, 1))) - 1) * 256
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 20, 1))) - 1) * 16
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 21, 1))) - 1)
                    + 1
                ) || '-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 9, 8)) < 'ffffffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 8)) || printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 1, 8)) < 'ffffffff' THEN
                printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '00000000-0000-' || sync_meta.device_id
            ELSE
                'ffffffffffffffff-ffff-' || sync_meta.device_id
        END
        FROM (SELECT printf('%016x', max(0, CAST(ROUND(unixepoch('subsec') * 1000) AS INTEGER))) AS now_hex)
    )
    WHERE id = 1;
    INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
    VALUES ('tags', json_object('id', NEW.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'tags',
        json_object('id', NEW.id),
        'update',
        json_object('id', NEW.id, 'name', NEW.name, 'created_at', NEW.created_at),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_tags_ad
AFTER DELETE ON tags
WHEN (SELECT suppress_triggers FROM sync_control WHERE id = 1) = 0
BEGIN
    UPDATE sync_meta
    SET last_hlc = (
        SELECT CASE
            WHEN now_hex > lower(substr(sync_meta.last_hlc, 1, 16)) THEN
                now_hex || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 18, 4)) < 'ffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 16)) || '-' || printf(
                    '%04x',
                    (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 18, 1))) - 1) * 4096
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 19, 1))) - 1) * 256
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 20, 1))) - 1) * 16
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 21, 1))) - 1)
                    + 1
                ) || '-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 9, 8)) < 'ffffffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 8)) || printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 1, 8)) < 'ffffffff' THEN
                printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '00000000-0000-' || sync_meta.device_id
            ELSE
                'ffffffffffffffff-ffff-' || sync_meta.device_id
        END
        FROM (SELECT printf('%016x', max(0, CAST(ROUND(unixepoch('subsec') * 1000) AS INTEGER))) AS now_hex)
    )
    WHERE id = 1;
    INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
    VALUES ('tags', json_object('id', OLD.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 1)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'tags',
        json_object('id', OLD.id),
        'delete',
        NULL,
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

-- Triggers for print_profiles
CREATE TRIGGER IF NOT EXISTS trg_sync_print_profiles_ai
AFTER INSERT ON print_profiles
WHEN (SELECT suppress_triggers FROM sync_control WHERE id = 1) = 0
BEGIN
    UPDATE sync_meta
    SET last_hlc = (
        SELECT CASE
            WHEN now_hex > lower(substr(sync_meta.last_hlc, 1, 16)) THEN
                now_hex || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 18, 4)) < 'ffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 16)) || '-' || printf(
                    '%04x',
                    (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 18, 1))) - 1) * 4096
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 19, 1))) - 1) * 256
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 20, 1))) - 1) * 16
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 21, 1))) - 1)
                    + 1
                ) || '-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 9, 8)) < 'ffffffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 8)) || printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 1, 8)) < 'ffffffff' THEN
                printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '00000000-0000-' || sync_meta.device_id
            ELSE
                'ffffffffffffffff-ffff-' || sync_meta.device_id
        END
        FROM (SELECT printf('%016x', max(0, CAST(ROUND(unixepoch('subsec') * 1000) AS INTEGER))) AS now_hex)
    )
    WHERE id = 1;
    INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
    VALUES ('print_profiles', json_object('id', NEW.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'print_profiles',
        json_object('id', NEW.id),
        'insert',
        json_object('id', NEW.id, 'name', NEW.name, 'paper_size', NEW.paper_size, 'paper_source', NEW.paper_source, 'copies', NEW.copies, 'color_mode', NEW.color_mode, 'duplex_mode', NEW.duplex_mode, 'scaling_mode', NEW.scaling_mode, 'created_at', NEW.created_at, 'updated_at', NEW.updated_at),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_print_profiles_au
AFTER UPDATE ON print_profiles
WHEN (SELECT suppress_triggers FROM sync_control WHERE id = 1) = 0
BEGIN
    UPDATE sync_meta
    SET last_hlc = (
        SELECT CASE
            WHEN now_hex > lower(substr(sync_meta.last_hlc, 1, 16)) THEN
                now_hex || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 18, 4)) < 'ffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 16)) || '-' || printf(
                    '%04x',
                    (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 18, 1))) - 1) * 4096
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 19, 1))) - 1) * 256
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 20, 1))) - 1) * 16
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 21, 1))) - 1)
                    + 1
                ) || '-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 9, 8)) < 'ffffffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 8)) || printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 1, 8)) < 'ffffffff' THEN
                printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '00000000-0000-' || sync_meta.device_id
            ELSE
                'ffffffffffffffff-ffff-' || sync_meta.device_id
        END
        FROM (SELECT printf('%016x', max(0, CAST(ROUND(unixepoch('subsec') * 1000) AS INTEGER))) AS now_hex)
    )
    WHERE id = 1;
    INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
    VALUES ('print_profiles', json_object('id', NEW.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'print_profiles',
        json_object('id', NEW.id),
        'update',
        json_object('id', NEW.id, 'name', NEW.name, 'paper_size', NEW.paper_size, 'paper_source', NEW.paper_source, 'copies', NEW.copies, 'color_mode', NEW.color_mode, 'duplex_mode', NEW.duplex_mode, 'scaling_mode', NEW.scaling_mode, 'created_at', NEW.created_at, 'updated_at', NEW.updated_at),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_print_profiles_ad
AFTER DELETE ON print_profiles
WHEN (SELECT suppress_triggers FROM sync_control WHERE id = 1) = 0
BEGIN
    UPDATE sync_meta
    SET last_hlc = (
        SELECT CASE
            WHEN now_hex > lower(substr(sync_meta.last_hlc, 1, 16)) THEN
                now_hex || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 18, 4)) < 'ffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 16)) || '-' || printf(
                    '%04x',
                    (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 18, 1))) - 1) * 4096
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 19, 1))) - 1) * 256
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 20, 1))) - 1) * 16
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 21, 1))) - 1)
                    + 1
                ) || '-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 9, 8)) < 'ffffffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 8)) || printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 1, 8)) < 'ffffffff' THEN
                printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '00000000-0000-' || sync_meta.device_id
            ELSE
                'ffffffffffffffff-ffff-' || sync_meta.device_id
        END
        FROM (SELECT printf('%016x', max(0, CAST(ROUND(unixepoch('subsec') * 1000) AS INTEGER))) AS now_hex)
    )
    WHERE id = 1;
    INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
    VALUES ('print_profiles', json_object('id', OLD.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 1)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'print_profiles',
        json_object('id', OLD.id),
        'delete',
        NULL,
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

-- Triggers for asset_groups
CREATE TRIGGER IF NOT EXISTS trg_sync_asset_groups_ai
AFTER INSERT ON asset_groups
WHEN (SELECT suppress_triggers FROM sync_control WHERE id = 1) = 0
BEGIN
    UPDATE sync_meta
    SET last_hlc = (
        SELECT CASE
            WHEN now_hex > lower(substr(sync_meta.last_hlc, 1, 16)) THEN
                now_hex || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 18, 4)) < 'ffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 16)) || '-' || printf(
                    '%04x',
                    (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 18, 1))) - 1) * 4096
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 19, 1))) - 1) * 256
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 20, 1))) - 1) * 16
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 21, 1))) - 1)
                    + 1
                ) || '-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 9, 8)) < 'ffffffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 8)) || printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 1, 8)) < 'ffffffff' THEN
                printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '00000000-0000-' || sync_meta.device_id
            ELSE
                'ffffffffffffffff-ffff-' || sync_meta.device_id
        END
        FROM (SELECT printf('%016x', max(0, CAST(ROUND(unixepoch('subsec') * 1000) AS INTEGER))) AS now_hex)
    )
    WHERE id = 1;
    INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
    VALUES ('asset_groups', json_object('id', NEW.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'asset_groups',
        json_object('id', NEW.id),
        'insert',
        json_object('id', NEW.id, 'title', NEW.title, 'notes_markdown', NEW.notes_markdown, 'cover_asset_id', NEW.cover_asset_id, 'created_at', NEW.created_at, 'updated_at', NEW.updated_at),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_asset_groups_au
AFTER UPDATE ON asset_groups
WHEN (SELECT suppress_triggers FROM sync_control WHERE id = 1) = 0
BEGIN
    UPDATE sync_meta
    SET last_hlc = (
        SELECT CASE
            WHEN now_hex > lower(substr(sync_meta.last_hlc, 1, 16)) THEN
                now_hex || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 18, 4)) < 'ffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 16)) || '-' || printf(
                    '%04x',
                    (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 18, 1))) - 1) * 4096
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 19, 1))) - 1) * 256
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 20, 1))) - 1) * 16
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 21, 1))) - 1)
                    + 1
                ) || '-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 9, 8)) < 'ffffffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 8)) || printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 1, 8)) < 'ffffffff' THEN
                printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '00000000-0000-' || sync_meta.device_id
            ELSE
                'ffffffffffffffff-ffff-' || sync_meta.device_id
        END
        FROM (SELECT printf('%016x', max(0, CAST(ROUND(unixepoch('subsec') * 1000) AS INTEGER))) AS now_hex)
    )
    WHERE id = 1;
    INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
    VALUES ('asset_groups', json_object('id', NEW.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'asset_groups',
        json_object('id', NEW.id),
        'update',
        json_object('id', NEW.id, 'title', NEW.title, 'notes_markdown', NEW.notes_markdown, 'cover_asset_id', NEW.cover_asset_id, 'created_at', NEW.created_at, 'updated_at', NEW.updated_at),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_asset_groups_ad
AFTER DELETE ON asset_groups
WHEN (SELECT suppress_triggers FROM sync_control WHERE id = 1) = 0
BEGIN
    UPDATE sync_meta
    SET last_hlc = (
        SELECT CASE
            WHEN now_hex > lower(substr(sync_meta.last_hlc, 1, 16)) THEN
                now_hex || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 18, 4)) < 'ffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 16)) || '-' || printf(
                    '%04x',
                    (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 18, 1))) - 1) * 4096
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 19, 1))) - 1) * 256
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 20, 1))) - 1) * 16
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 21, 1))) - 1)
                    + 1
                ) || '-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 9, 8)) < 'ffffffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 8)) || printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 1, 8)) < 'ffffffff' THEN
                printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '00000000-0000-' || sync_meta.device_id
            ELSE
                'ffffffffffffffff-ffff-' || sync_meta.device_id
        END
        FROM (SELECT printf('%016x', max(0, CAST(ROUND(unixepoch('subsec') * 1000) AS INTEGER))) AS now_hex)
    )
    WHERE id = 1;
    INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
    VALUES ('asset_groups', json_object('id', OLD.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 1)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'asset_groups',
        json_object('id', OLD.id),
        'delete',
        NULL,
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

-- Triggers for lessons
CREATE TRIGGER IF NOT EXISTS trg_sync_lessons_ai
AFTER INSERT ON lessons
WHEN (SELECT suppress_triggers FROM sync_control WHERE id = 1) = 0
BEGIN
    UPDATE sync_meta
    SET last_hlc = (
        SELECT CASE
            WHEN now_hex > lower(substr(sync_meta.last_hlc, 1, 16)) THEN
                now_hex || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 18, 4)) < 'ffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 16)) || '-' || printf(
                    '%04x',
                    (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 18, 1))) - 1) * 4096
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 19, 1))) - 1) * 256
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 20, 1))) - 1) * 16
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 21, 1))) - 1)
                    + 1
                ) || '-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 9, 8)) < 'ffffffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 8)) || printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 1, 8)) < 'ffffffff' THEN
                printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '00000000-0000-' || sync_meta.device_id
            ELSE
                'ffffffffffffffff-ffff-' || sync_meta.device_id
        END
        FROM (SELECT printf('%016x', max(0, CAST(ROUND(unixepoch('subsec') * 1000) AS INTEGER))) AS now_hex)
    )
    WHERE id = 1;
    INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
    VALUES ('lessons', json_object('id', NEW.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'lessons',
        json_object('id', NEW.id),
        'insert',
        json_object('id', NEW.id, 'title', NEW.title, 'aims_markdown', NEW.aims_markdown, 'cover_asset_id', NEW.cover_asset_id, 'created_at', NEW.created_at, 'updated_at', NEW.updated_at),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_lessons_au
AFTER UPDATE ON lessons
WHEN (SELECT suppress_triggers FROM sync_control WHERE id = 1) = 0
BEGIN
    UPDATE sync_meta
    SET last_hlc = (
        SELECT CASE
            WHEN now_hex > lower(substr(sync_meta.last_hlc, 1, 16)) THEN
                now_hex || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 18, 4)) < 'ffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 16)) || '-' || printf(
                    '%04x',
                    (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 18, 1))) - 1) * 4096
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 19, 1))) - 1) * 256
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 20, 1))) - 1) * 16
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 21, 1))) - 1)
                    + 1
                ) || '-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 9, 8)) < 'ffffffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 8)) || printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 1, 8)) < 'ffffffff' THEN
                printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '00000000-0000-' || sync_meta.device_id
            ELSE
                'ffffffffffffffff-ffff-' || sync_meta.device_id
        END
        FROM (SELECT printf('%016x', max(0, CAST(ROUND(unixepoch('subsec') * 1000) AS INTEGER))) AS now_hex)
    )
    WHERE id = 1;
    INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
    VALUES ('lessons', json_object('id', NEW.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'lessons',
        json_object('id', NEW.id),
        'update',
        json_object('id', NEW.id, 'title', NEW.title, 'aims_markdown', NEW.aims_markdown, 'cover_asset_id', NEW.cover_asset_id, 'created_at', NEW.created_at, 'updated_at', NEW.updated_at),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_lessons_ad
AFTER DELETE ON lessons
WHEN (SELECT suppress_triggers FROM sync_control WHERE id = 1) = 0
BEGIN
    UPDATE sync_meta
    SET last_hlc = (
        SELECT CASE
            WHEN now_hex > lower(substr(sync_meta.last_hlc, 1, 16)) THEN
                now_hex || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 18, 4)) < 'ffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 16)) || '-' || printf(
                    '%04x',
                    (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 18, 1))) - 1) * 4096
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 19, 1))) - 1) * 256
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 20, 1))) - 1) * 16
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 21, 1))) - 1)
                    + 1
                ) || '-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 9, 8)) < 'ffffffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 8)) || printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 1, 8)) < 'ffffffff' THEN
                printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '00000000-0000-' || sync_meta.device_id
            ELSE
                'ffffffffffffffff-ffff-' || sync_meta.device_id
        END
        FROM (SELECT printf('%016x', max(0, CAST(ROUND(unixepoch('subsec') * 1000) AS INTEGER))) AS now_hex)
    )
    WHERE id = 1;
    INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
    VALUES ('lessons', json_object('id', OLD.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 1)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'lessons',
        json_object('id', OLD.id),
        'delete',
        NULL,
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

-- Triggers for assets
CREATE TRIGGER IF NOT EXISTS trg_sync_assets_ai
AFTER INSERT ON assets
WHEN (SELECT suppress_triggers FROM sync_control WHERE id = 1) = 0
BEGIN
    UPDATE sync_meta
    SET last_hlc = (
        SELECT CASE
            WHEN now_hex > lower(substr(sync_meta.last_hlc, 1, 16)) THEN
                now_hex || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 18, 4)) < 'ffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 16)) || '-' || printf(
                    '%04x',
                    (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 18, 1))) - 1) * 4096
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 19, 1))) - 1) * 256
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 20, 1))) - 1) * 16
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 21, 1))) - 1)
                    + 1
                ) || '-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 9, 8)) < 'ffffffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 8)) || printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 1, 8)) < 'ffffffff' THEN
                printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '00000000-0000-' || sync_meta.device_id
            ELSE
                'ffffffffffffffff-ffff-' || sync_meta.device_id
        END
        FROM (SELECT printf('%016x', max(0, CAST(ROUND(unixepoch('subsec') * 1000) AS INTEGER))) AS now_hex)
    )
    WHERE id = 1;
    INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
    VALUES ('assets', json_object('id', NEW.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'assets',
        json_object('id', NEW.id),
        'insert',
        json_object('id', NEW.id, 'title', NEW.title, 'notes_markdown', NEW.notes_markdown, 'filename', NEW.filename, 'relative_path', NEW.relative_path, 'mime_type', NEW.mime_type, 'kind', NEW.kind, 'size_bytes', NEW.size_bytes, 'created_at', NEW.created_at, 'updated_at', NEW.updated_at, 'group_id', NEW.group_id, 'group_sort_order', NEW.group_sort_order, 'print_profile_id', NEW.print_profile_id, 'print_overrides_json', NEW.print_overrides_json, 'prep_steps_json', NEW.prep_steps_json, 'prep_no_prep_needed', NEW.prep_no_prep_needed, 'already_made', NEW.already_made, 'content_sha256', NEW.content_sha256),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_assets_au
AFTER UPDATE ON assets
WHEN (SELECT suppress_triggers FROM sync_control WHERE id = 1) = 0
BEGIN
    UPDATE sync_meta
    SET last_hlc = (
        SELECT CASE
            WHEN now_hex > lower(substr(sync_meta.last_hlc, 1, 16)) THEN
                now_hex || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 18, 4)) < 'ffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 16)) || '-' || printf(
                    '%04x',
                    (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 18, 1))) - 1) * 4096
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 19, 1))) - 1) * 256
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 20, 1))) - 1) * 16
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 21, 1))) - 1)
                    + 1
                ) || '-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 9, 8)) < 'ffffffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 8)) || printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 1, 8)) < 'ffffffff' THEN
                printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '00000000-0000-' || sync_meta.device_id
            ELSE
                'ffffffffffffffff-ffff-' || sync_meta.device_id
        END
        FROM (SELECT printf('%016x', max(0, CAST(ROUND(unixepoch('subsec') * 1000) AS INTEGER))) AS now_hex)
    )
    WHERE id = 1;
    INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
    VALUES ('assets', json_object('id', NEW.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'assets',
        json_object('id', NEW.id),
        'update',
        json_object('id', NEW.id, 'title', NEW.title, 'notes_markdown', NEW.notes_markdown, 'filename', NEW.filename, 'relative_path', NEW.relative_path, 'mime_type', NEW.mime_type, 'kind', NEW.kind, 'size_bytes', NEW.size_bytes, 'created_at', NEW.created_at, 'updated_at', NEW.updated_at, 'group_id', NEW.group_id, 'group_sort_order', NEW.group_sort_order, 'print_profile_id', NEW.print_profile_id, 'print_overrides_json', NEW.print_overrides_json, 'prep_steps_json', NEW.prep_steps_json, 'prep_no_prep_needed', NEW.prep_no_prep_needed, 'already_made', NEW.already_made, 'content_sha256', NEW.content_sha256),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_assets_ad
AFTER DELETE ON assets
WHEN (SELECT suppress_triggers FROM sync_control WHERE id = 1) = 0
BEGIN
    UPDATE sync_meta
    SET last_hlc = (
        SELECT CASE
            WHEN now_hex > lower(substr(sync_meta.last_hlc, 1, 16)) THEN
                now_hex || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 18, 4)) < 'ffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 16)) || '-' || printf(
                    '%04x',
                    (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 18, 1))) - 1) * 4096
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 19, 1))) - 1) * 256
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 20, 1))) - 1) * 16
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 21, 1))) - 1)
                    + 1
                ) || '-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 9, 8)) < 'ffffffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 8)) || printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 1, 8)) < 'ffffffff' THEN
                printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '00000000-0000-' || sync_meta.device_id
            ELSE
                'ffffffffffffffff-ffff-' || sync_meta.device_id
        END
        FROM (SELECT printf('%016x', max(0, CAST(ROUND(unixepoch('subsec') * 1000) AS INTEGER))) AS now_hex)
    )
    WHERE id = 1;
    INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
    VALUES ('assets', json_object('id', OLD.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 1)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'assets',
        json_object('id', OLD.id),
        'delete',
        NULL,
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

-- Triggers for props
CREATE TRIGGER IF NOT EXISTS trg_sync_props_ai
AFTER INSERT ON props
WHEN (SELECT suppress_triggers FROM sync_control WHERE id = 1) = 0
BEGIN
    UPDATE sync_meta
    SET last_hlc = (
        SELECT CASE
            WHEN now_hex > lower(substr(sync_meta.last_hlc, 1, 16)) THEN
                now_hex || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 18, 4)) < 'ffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 16)) || '-' || printf(
                    '%04x',
                    (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 18, 1))) - 1) * 4096
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 19, 1))) - 1) * 256
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 20, 1))) - 1) * 16
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 21, 1))) - 1)
                    + 1
                ) || '-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 9, 8)) < 'ffffffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 8)) || printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 1, 8)) < 'ffffffff' THEN
                printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '00000000-0000-' || sync_meta.device_id
            ELSE
                'ffffffffffffffff-ffff-' || sync_meta.device_id
        END
        FROM (SELECT printf('%016x', max(0, CAST(ROUND(unixepoch('subsec') * 1000) AS INTEGER))) AS now_hex)
    )
    WHERE id = 1;
    INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
    VALUES ('props', json_object('id', NEW.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'props',
        json_object('id', NEW.id),
        'insert',
        json_object('id', NEW.id, 'lesson_id', NEW.lesson_id, 'label', NEW.label, 'sort_order', NEW.sort_order, 'created_at', NEW.created_at),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_props_au
AFTER UPDATE ON props
WHEN (SELECT suppress_triggers FROM sync_control WHERE id = 1) = 0
BEGIN
    UPDATE sync_meta
    SET last_hlc = (
        SELECT CASE
            WHEN now_hex > lower(substr(sync_meta.last_hlc, 1, 16)) THEN
                now_hex || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 18, 4)) < 'ffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 16)) || '-' || printf(
                    '%04x',
                    (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 18, 1))) - 1) * 4096
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 19, 1))) - 1) * 256
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 20, 1))) - 1) * 16
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 21, 1))) - 1)
                    + 1
                ) || '-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 9, 8)) < 'ffffffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 8)) || printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 1, 8)) < 'ffffffff' THEN
                printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '00000000-0000-' || sync_meta.device_id
            ELSE
                'ffffffffffffffff-ffff-' || sync_meta.device_id
        END
        FROM (SELECT printf('%016x', max(0, CAST(ROUND(unixepoch('subsec') * 1000) AS INTEGER))) AS now_hex)
    )
    WHERE id = 1;
    INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
    VALUES ('props', json_object('id', NEW.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'props',
        json_object('id', NEW.id),
        'update',
        json_object('id', NEW.id, 'lesson_id', NEW.lesson_id, 'label', NEW.label, 'sort_order', NEW.sort_order, 'created_at', NEW.created_at),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_props_ad
AFTER DELETE ON props
WHEN (SELECT suppress_triggers FROM sync_control WHERE id = 1) = 0
BEGIN
    UPDATE sync_meta
    SET last_hlc = (
        SELECT CASE
            WHEN now_hex > lower(substr(sync_meta.last_hlc, 1, 16)) THEN
                now_hex || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 18, 4)) < 'ffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 16)) || '-' || printf(
                    '%04x',
                    (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 18, 1))) - 1) * 4096
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 19, 1))) - 1) * 256
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 20, 1))) - 1) * 16
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 21, 1))) - 1)
                    + 1
                ) || '-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 9, 8)) < 'ffffffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 8)) || printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 1, 8)) < 'ffffffff' THEN
                printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '00000000-0000-' || sync_meta.device_id
            ELSE
                'ffffffffffffffff-ffff-' || sync_meta.device_id
        END
        FROM (SELECT printf('%016x', max(0, CAST(ROUND(unixepoch('subsec') * 1000) AS INTEGER))) AS now_hex)
    )
    WHERE id = 1;
    INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
    VALUES ('props', json_object('id', OLD.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 1)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'props',
        json_object('id', OLD.id),
        'delete',
        NULL,
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

-- Triggers for lesson_themes
CREATE TRIGGER IF NOT EXISTS trg_sync_lesson_themes_ai
AFTER INSERT ON lesson_themes
WHEN (SELECT suppress_triggers FROM sync_control WHERE id = 1) = 0
BEGIN
    UPDATE sync_meta
    SET last_hlc = (
        SELECT CASE
            WHEN now_hex > lower(substr(sync_meta.last_hlc, 1, 16)) THEN
                now_hex || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 18, 4)) < 'ffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 16)) || '-' || printf(
                    '%04x',
                    (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 18, 1))) - 1) * 4096
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 19, 1))) - 1) * 256
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 20, 1))) - 1) * 16
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 21, 1))) - 1)
                    + 1
                ) || '-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 9, 8)) < 'ffffffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 8)) || printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 1, 8)) < 'ffffffff' THEN
                printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '00000000-0000-' || sync_meta.device_id
            ELSE
                'ffffffffffffffff-ffff-' || sync_meta.device_id
        END
        FROM (SELECT printf('%016x', max(0, CAST(ROUND(unixepoch('subsec') * 1000) AS INTEGER))) AS now_hex)
    )
    WHERE id = 1;
    INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
    VALUES ('lesson_themes', json_object('lesson_id', NEW.lesson_id, 'theme_id', NEW.theme_id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'lesson_themes',
        json_object('lesson_id', NEW.lesson_id, 'theme_id', NEW.theme_id),
        'insert',
        json_object('lesson_id', NEW.lesson_id, 'theme_id', NEW.theme_id),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_lesson_themes_au
AFTER UPDATE ON lesson_themes
WHEN (SELECT suppress_triggers FROM sync_control WHERE id = 1) = 0
BEGIN
    UPDATE sync_meta
    SET last_hlc = (
        SELECT CASE
            WHEN now_hex > lower(substr(sync_meta.last_hlc, 1, 16)) THEN
                now_hex || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 18, 4)) < 'ffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 16)) || '-' || printf(
                    '%04x',
                    (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 18, 1))) - 1) * 4096
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 19, 1))) - 1) * 256
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 20, 1))) - 1) * 16
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 21, 1))) - 1)
                    + 1
                ) || '-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 9, 8)) < 'ffffffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 8)) || printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 1, 8)) < 'ffffffff' THEN
                printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '00000000-0000-' || sync_meta.device_id
            ELSE
                'ffffffffffffffff-ffff-' || sync_meta.device_id
        END
        FROM (SELECT printf('%016x', max(0, CAST(ROUND(unixepoch('subsec') * 1000) AS INTEGER))) AS now_hex)
    )
    WHERE id = 1;
    INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
    VALUES ('lesson_themes', json_object('lesson_id', NEW.lesson_id, 'theme_id', NEW.theme_id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'lesson_themes',
        json_object('lesson_id', NEW.lesson_id, 'theme_id', NEW.theme_id),
        'update',
        json_object('lesson_id', NEW.lesson_id, 'theme_id', NEW.theme_id),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_lesson_themes_ad
AFTER DELETE ON lesson_themes
WHEN (SELECT suppress_triggers FROM sync_control WHERE id = 1) = 0
BEGIN
    UPDATE sync_meta
    SET last_hlc = (
        SELECT CASE
            WHEN now_hex > lower(substr(sync_meta.last_hlc, 1, 16)) THEN
                now_hex || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 18, 4)) < 'ffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 16)) || '-' || printf(
                    '%04x',
                    (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 18, 1))) - 1) * 4096
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 19, 1))) - 1) * 256
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 20, 1))) - 1) * 16
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 21, 1))) - 1)
                    + 1
                ) || '-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 9, 8)) < 'ffffffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 8)) || printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 1, 8)) < 'ffffffff' THEN
                printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '00000000-0000-' || sync_meta.device_id
            ELSE
                'ffffffffffffffff-ffff-' || sync_meta.device_id
        END
        FROM (SELECT printf('%016x', max(0, CAST(ROUND(unixepoch('subsec') * 1000) AS INTEGER))) AS now_hex)
    )
    WHERE id = 1;
    INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
    VALUES ('lesson_themes', json_object('lesson_id', OLD.lesson_id, 'theme_id', OLD.theme_id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 1)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'lesson_themes',
        json_object('lesson_id', OLD.lesson_id, 'theme_id', OLD.theme_id),
        'delete',
        NULL,
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

-- Triggers for lesson_tags
CREATE TRIGGER IF NOT EXISTS trg_sync_lesson_tags_ai
AFTER INSERT ON lesson_tags
WHEN (SELECT suppress_triggers FROM sync_control WHERE id = 1) = 0
BEGIN
    UPDATE sync_meta
    SET last_hlc = (
        SELECT CASE
            WHEN now_hex > lower(substr(sync_meta.last_hlc, 1, 16)) THEN
                now_hex || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 18, 4)) < 'ffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 16)) || '-' || printf(
                    '%04x',
                    (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 18, 1))) - 1) * 4096
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 19, 1))) - 1) * 256
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 20, 1))) - 1) * 16
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 21, 1))) - 1)
                    + 1
                ) || '-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 9, 8)) < 'ffffffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 8)) || printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 1, 8)) < 'ffffffff' THEN
                printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '00000000-0000-' || sync_meta.device_id
            ELSE
                'ffffffffffffffff-ffff-' || sync_meta.device_id
        END
        FROM (SELECT printf('%016x', max(0, CAST(ROUND(unixepoch('subsec') * 1000) AS INTEGER))) AS now_hex)
    )
    WHERE id = 1;
    INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
    VALUES ('lesson_tags', json_object('lesson_id', NEW.lesson_id, 'tag_id', NEW.tag_id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'lesson_tags',
        json_object('lesson_id', NEW.lesson_id, 'tag_id', NEW.tag_id),
        'insert',
        json_object('lesson_id', NEW.lesson_id, 'tag_id', NEW.tag_id),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_lesson_tags_au
AFTER UPDATE ON lesson_tags
WHEN (SELECT suppress_triggers FROM sync_control WHERE id = 1) = 0
BEGIN
    UPDATE sync_meta
    SET last_hlc = (
        SELECT CASE
            WHEN now_hex > lower(substr(sync_meta.last_hlc, 1, 16)) THEN
                now_hex || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 18, 4)) < 'ffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 16)) || '-' || printf(
                    '%04x',
                    (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 18, 1))) - 1) * 4096
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 19, 1))) - 1) * 256
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 20, 1))) - 1) * 16
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 21, 1))) - 1)
                    + 1
                ) || '-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 9, 8)) < 'ffffffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 8)) || printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 1, 8)) < 'ffffffff' THEN
                printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '00000000-0000-' || sync_meta.device_id
            ELSE
                'ffffffffffffffff-ffff-' || sync_meta.device_id
        END
        FROM (SELECT printf('%016x', max(0, CAST(ROUND(unixepoch('subsec') * 1000) AS INTEGER))) AS now_hex)
    )
    WHERE id = 1;
    INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
    VALUES ('lesson_tags', json_object('lesson_id', NEW.lesson_id, 'tag_id', NEW.tag_id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'lesson_tags',
        json_object('lesson_id', NEW.lesson_id, 'tag_id', NEW.tag_id),
        'update',
        json_object('lesson_id', NEW.lesson_id, 'tag_id', NEW.tag_id),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_lesson_tags_ad
AFTER DELETE ON lesson_tags
WHEN (SELECT suppress_triggers FROM sync_control WHERE id = 1) = 0
BEGIN
    UPDATE sync_meta
    SET last_hlc = (
        SELECT CASE
            WHEN now_hex > lower(substr(sync_meta.last_hlc, 1, 16)) THEN
                now_hex || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 18, 4)) < 'ffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 16)) || '-' || printf(
                    '%04x',
                    (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 18, 1))) - 1) * 4096
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 19, 1))) - 1) * 256
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 20, 1))) - 1) * 16
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 21, 1))) - 1)
                    + 1
                ) || '-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 9, 8)) < 'ffffffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 8)) || printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 1, 8)) < 'ffffffff' THEN
                printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '00000000-0000-' || sync_meta.device_id
            ELSE
                'ffffffffffffffff-ffff-' || sync_meta.device_id
        END
        FROM (SELECT printf('%016x', max(0, CAST(ROUND(unixepoch('subsec') * 1000) AS INTEGER))) AS now_hex)
    )
    WHERE id = 1;
    INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
    VALUES ('lesson_tags', json_object('lesson_id', OLD.lesson_id, 'tag_id', OLD.tag_id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 1)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'lesson_tags',
        json_object('lesson_id', OLD.lesson_id, 'tag_id', OLD.tag_id),
        'delete',
        NULL,
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

-- Triggers for lesson_assets
CREATE TRIGGER IF NOT EXISTS trg_sync_lesson_assets_ai
AFTER INSERT ON lesson_assets
WHEN (SELECT suppress_triggers FROM sync_control WHERE id = 1) = 0
BEGIN
    UPDATE sync_meta
    SET last_hlc = (
        SELECT CASE
            WHEN now_hex > lower(substr(sync_meta.last_hlc, 1, 16)) THEN
                now_hex || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 18, 4)) < 'ffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 16)) || '-' || printf(
                    '%04x',
                    (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 18, 1))) - 1) * 4096
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 19, 1))) - 1) * 256
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 20, 1))) - 1) * 16
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 21, 1))) - 1)
                    + 1
                ) || '-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 9, 8)) < 'ffffffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 8)) || printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 1, 8)) < 'ffffffff' THEN
                printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '00000000-0000-' || sync_meta.device_id
            ELSE
                'ffffffffffffffff-ffff-' || sync_meta.device_id
        END
        FROM (SELECT printf('%016x', max(0, CAST(ROUND(unixepoch('subsec') * 1000) AS INTEGER))) AS now_hex)
    )
    WHERE id = 1;
    INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
    VALUES ('lesson_assets', json_object('asset_id', NEW.asset_id, 'lesson_id', NEW.lesson_id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'lesson_assets',
        json_object('asset_id', NEW.asset_id, 'lesson_id', NEW.lesson_id),
        'insert',
        json_object('lesson_id', NEW.lesson_id, 'asset_id', NEW.asset_id, 'sort_order', NEW.sort_order, 'created_at', NEW.created_at),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_lesson_assets_au
AFTER UPDATE ON lesson_assets
WHEN (SELECT suppress_triggers FROM sync_control WHERE id = 1) = 0
BEGIN
    UPDATE sync_meta
    SET last_hlc = (
        SELECT CASE
            WHEN now_hex > lower(substr(sync_meta.last_hlc, 1, 16)) THEN
                now_hex || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 18, 4)) < 'ffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 16)) || '-' || printf(
                    '%04x',
                    (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 18, 1))) - 1) * 4096
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 19, 1))) - 1) * 256
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 20, 1))) - 1) * 16
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 21, 1))) - 1)
                    + 1
                ) || '-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 9, 8)) < 'ffffffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 8)) || printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 1, 8)) < 'ffffffff' THEN
                printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '00000000-0000-' || sync_meta.device_id
            ELSE
                'ffffffffffffffff-ffff-' || sync_meta.device_id
        END
        FROM (SELECT printf('%016x', max(0, CAST(ROUND(unixepoch('subsec') * 1000) AS INTEGER))) AS now_hex)
    )
    WHERE id = 1;
    INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
    VALUES ('lesson_assets', json_object('asset_id', NEW.asset_id, 'lesson_id', NEW.lesson_id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'lesson_assets',
        json_object('asset_id', NEW.asset_id, 'lesson_id', NEW.lesson_id),
        'update',
        json_object('lesson_id', NEW.lesson_id, 'asset_id', NEW.asset_id, 'sort_order', NEW.sort_order, 'created_at', NEW.created_at),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_lesson_assets_ad
AFTER DELETE ON lesson_assets
WHEN (SELECT suppress_triggers FROM sync_control WHERE id = 1) = 0
BEGIN
    UPDATE sync_meta
    SET last_hlc = (
        SELECT CASE
            WHEN now_hex > lower(substr(sync_meta.last_hlc, 1, 16)) THEN
                now_hex || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 18, 4)) < 'ffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 16)) || '-' || printf(
                    '%04x',
                    (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 18, 1))) - 1) * 4096
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 19, 1))) - 1) * 256
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 20, 1))) - 1) * 16
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 21, 1))) - 1)
                    + 1
                ) || '-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 9, 8)) < 'ffffffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 8)) || printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 1, 8)) < 'ffffffff' THEN
                printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '00000000-0000-' || sync_meta.device_id
            ELSE
                'ffffffffffffffff-ffff-' || sync_meta.device_id
        END
        FROM (SELECT printf('%016x', max(0, CAST(ROUND(unixepoch('subsec') * 1000) AS INTEGER))) AS now_hex)
    )
    WHERE id = 1;
    INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
    VALUES ('lesson_assets', json_object('asset_id', OLD.asset_id, 'lesson_id', OLD.lesson_id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 1)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'lesson_assets',
        json_object('asset_id', OLD.asset_id, 'lesson_id', OLD.lesson_id),
        'delete',
        NULL,
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

-- Triggers for asset_themes
CREATE TRIGGER IF NOT EXISTS trg_sync_asset_themes_ai
AFTER INSERT ON asset_themes
WHEN (SELECT suppress_triggers FROM sync_control WHERE id = 1) = 0
BEGIN
    UPDATE sync_meta
    SET last_hlc = (
        SELECT CASE
            WHEN now_hex > lower(substr(sync_meta.last_hlc, 1, 16)) THEN
                now_hex || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 18, 4)) < 'ffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 16)) || '-' || printf(
                    '%04x',
                    (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 18, 1))) - 1) * 4096
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 19, 1))) - 1) * 256
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 20, 1))) - 1) * 16
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 21, 1))) - 1)
                    + 1
                ) || '-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 9, 8)) < 'ffffffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 8)) || printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 1, 8)) < 'ffffffff' THEN
                printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '00000000-0000-' || sync_meta.device_id
            ELSE
                'ffffffffffffffff-ffff-' || sync_meta.device_id
        END
        FROM (SELECT printf('%016x', max(0, CAST(ROUND(unixepoch('subsec') * 1000) AS INTEGER))) AS now_hex)
    )
    WHERE id = 1;
    INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
    VALUES ('asset_themes', json_object('asset_id', NEW.asset_id, 'theme_id', NEW.theme_id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'asset_themes',
        json_object('asset_id', NEW.asset_id, 'theme_id', NEW.theme_id),
        'insert',
        json_object('asset_id', NEW.asset_id, 'theme_id', NEW.theme_id),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_asset_themes_au
AFTER UPDATE ON asset_themes
WHEN (SELECT suppress_triggers FROM sync_control WHERE id = 1) = 0
BEGIN
    UPDATE sync_meta
    SET last_hlc = (
        SELECT CASE
            WHEN now_hex > lower(substr(sync_meta.last_hlc, 1, 16)) THEN
                now_hex || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 18, 4)) < 'ffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 16)) || '-' || printf(
                    '%04x',
                    (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 18, 1))) - 1) * 4096
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 19, 1))) - 1) * 256
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 20, 1))) - 1) * 16
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 21, 1))) - 1)
                    + 1
                ) || '-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 9, 8)) < 'ffffffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 8)) || printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 1, 8)) < 'ffffffff' THEN
                printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '00000000-0000-' || sync_meta.device_id
            ELSE
                'ffffffffffffffff-ffff-' || sync_meta.device_id
        END
        FROM (SELECT printf('%016x', max(0, CAST(ROUND(unixepoch('subsec') * 1000) AS INTEGER))) AS now_hex)
    )
    WHERE id = 1;
    INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
    VALUES ('asset_themes', json_object('asset_id', NEW.asset_id, 'theme_id', NEW.theme_id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'asset_themes',
        json_object('asset_id', NEW.asset_id, 'theme_id', NEW.theme_id),
        'update',
        json_object('asset_id', NEW.asset_id, 'theme_id', NEW.theme_id),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_asset_themes_ad
AFTER DELETE ON asset_themes
WHEN (SELECT suppress_triggers FROM sync_control WHERE id = 1) = 0
BEGIN
    UPDATE sync_meta
    SET last_hlc = (
        SELECT CASE
            WHEN now_hex > lower(substr(sync_meta.last_hlc, 1, 16)) THEN
                now_hex || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 18, 4)) < 'ffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 16)) || '-' || printf(
                    '%04x',
                    (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 18, 1))) - 1) * 4096
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 19, 1))) - 1) * 256
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 20, 1))) - 1) * 16
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 21, 1))) - 1)
                    + 1
                ) || '-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 9, 8)) < 'ffffffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 8)) || printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 1, 8)) < 'ffffffff' THEN
                printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '00000000-0000-' || sync_meta.device_id
            ELSE
                'ffffffffffffffff-ffff-' || sync_meta.device_id
        END
        FROM (SELECT printf('%016x', max(0, CAST(ROUND(unixepoch('subsec') * 1000) AS INTEGER))) AS now_hex)
    )
    WHERE id = 1;
    INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
    VALUES ('asset_themes', json_object('asset_id', OLD.asset_id, 'theme_id', OLD.theme_id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 1)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'asset_themes',
        json_object('asset_id', OLD.asset_id, 'theme_id', OLD.theme_id),
        'delete',
        NULL,
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

-- Triggers for asset_tags
CREATE TRIGGER IF NOT EXISTS trg_sync_asset_tags_ai
AFTER INSERT ON asset_tags
WHEN (SELECT suppress_triggers FROM sync_control WHERE id = 1) = 0
BEGIN
    UPDATE sync_meta
    SET last_hlc = (
        SELECT CASE
            WHEN now_hex > lower(substr(sync_meta.last_hlc, 1, 16)) THEN
                now_hex || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 18, 4)) < 'ffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 16)) || '-' || printf(
                    '%04x',
                    (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 18, 1))) - 1) * 4096
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 19, 1))) - 1) * 256
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 20, 1))) - 1) * 16
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 21, 1))) - 1)
                    + 1
                ) || '-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 9, 8)) < 'ffffffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 8)) || printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 1, 8)) < 'ffffffff' THEN
                printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '00000000-0000-' || sync_meta.device_id
            ELSE
                'ffffffffffffffff-ffff-' || sync_meta.device_id
        END
        FROM (SELECT printf('%016x', max(0, CAST(ROUND(unixepoch('subsec') * 1000) AS INTEGER))) AS now_hex)
    )
    WHERE id = 1;
    INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
    VALUES ('asset_tags', json_object('asset_id', NEW.asset_id, 'tag_id', NEW.tag_id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'asset_tags',
        json_object('asset_id', NEW.asset_id, 'tag_id', NEW.tag_id),
        'insert',
        json_object('asset_id', NEW.asset_id, 'tag_id', NEW.tag_id),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_asset_tags_au
AFTER UPDATE ON asset_tags
WHEN (SELECT suppress_triggers FROM sync_control WHERE id = 1) = 0
BEGIN
    UPDATE sync_meta
    SET last_hlc = (
        SELECT CASE
            WHEN now_hex > lower(substr(sync_meta.last_hlc, 1, 16)) THEN
                now_hex || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 18, 4)) < 'ffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 16)) || '-' || printf(
                    '%04x',
                    (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 18, 1))) - 1) * 4096
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 19, 1))) - 1) * 256
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 20, 1))) - 1) * 16
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 21, 1))) - 1)
                    + 1
                ) || '-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 9, 8)) < 'ffffffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 8)) || printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 1, 8)) < 'ffffffff' THEN
                printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '00000000-0000-' || sync_meta.device_id
            ELSE
                'ffffffffffffffff-ffff-' || sync_meta.device_id
        END
        FROM (SELECT printf('%016x', max(0, CAST(ROUND(unixepoch('subsec') * 1000) AS INTEGER))) AS now_hex)
    )
    WHERE id = 1;
    INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
    VALUES ('asset_tags', json_object('asset_id', NEW.asset_id, 'tag_id', NEW.tag_id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'asset_tags',
        json_object('asset_id', NEW.asset_id, 'tag_id', NEW.tag_id),
        'update',
        json_object('asset_id', NEW.asset_id, 'tag_id', NEW.tag_id),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_asset_tags_ad
AFTER DELETE ON asset_tags
WHEN (SELECT suppress_triggers FROM sync_control WHERE id = 1) = 0
BEGIN
    UPDATE sync_meta
    SET last_hlc = (
        SELECT CASE
            WHEN now_hex > lower(substr(sync_meta.last_hlc, 1, 16)) THEN
                now_hex || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 18, 4)) < 'ffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 16)) || '-' || printf(
                    '%04x',
                    (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 18, 1))) - 1) * 4096
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 19, 1))) - 1) * 256
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 20, 1))) - 1) * 16
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 21, 1))) - 1)
                    + 1
                ) || '-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 9, 8)) < 'ffffffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 8)) || printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 1, 8)) < 'ffffffff' THEN
                printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '00000000-0000-' || sync_meta.device_id
            ELSE
                'ffffffffffffffff-ffff-' || sync_meta.device_id
        END
        FROM (SELECT printf('%016x', max(0, CAST(ROUND(unixepoch('subsec') * 1000) AS INTEGER))) AS now_hex)
    )
    WHERE id = 1;
    INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
    VALUES ('asset_tags', json_object('asset_id', OLD.asset_id, 'tag_id', OLD.tag_id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 1)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'asset_tags',
        json_object('asset_id', OLD.asset_id, 'tag_id', OLD.tag_id),
        'delete',
        NULL,
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

-- Triggers for asset_group_themes
CREATE TRIGGER IF NOT EXISTS trg_sync_asset_group_themes_ai
AFTER INSERT ON asset_group_themes
WHEN (SELECT suppress_triggers FROM sync_control WHERE id = 1) = 0
BEGIN
    UPDATE sync_meta
    SET last_hlc = (
        SELECT CASE
            WHEN now_hex > lower(substr(sync_meta.last_hlc, 1, 16)) THEN
                now_hex || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 18, 4)) < 'ffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 16)) || '-' || printf(
                    '%04x',
                    (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 18, 1))) - 1) * 4096
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 19, 1))) - 1) * 256
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 20, 1))) - 1) * 16
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 21, 1))) - 1)
                    + 1
                ) || '-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 9, 8)) < 'ffffffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 8)) || printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 1, 8)) < 'ffffffff' THEN
                printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '00000000-0000-' || sync_meta.device_id
            ELSE
                'ffffffffffffffff-ffff-' || sync_meta.device_id
        END
        FROM (SELECT printf('%016x', max(0, CAST(ROUND(unixepoch('subsec') * 1000) AS INTEGER))) AS now_hex)
    )
    WHERE id = 1;
    INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
    VALUES ('asset_group_themes', json_object('group_id', NEW.group_id, 'theme_id', NEW.theme_id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'asset_group_themes',
        json_object('group_id', NEW.group_id, 'theme_id', NEW.theme_id),
        'insert',
        json_object('group_id', NEW.group_id, 'theme_id', NEW.theme_id),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_asset_group_themes_au
AFTER UPDATE ON asset_group_themes
WHEN (SELECT suppress_triggers FROM sync_control WHERE id = 1) = 0
BEGIN
    UPDATE sync_meta
    SET last_hlc = (
        SELECT CASE
            WHEN now_hex > lower(substr(sync_meta.last_hlc, 1, 16)) THEN
                now_hex || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 18, 4)) < 'ffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 16)) || '-' || printf(
                    '%04x',
                    (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 18, 1))) - 1) * 4096
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 19, 1))) - 1) * 256
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 20, 1))) - 1) * 16
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 21, 1))) - 1)
                    + 1
                ) || '-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 9, 8)) < 'ffffffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 8)) || printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 1, 8)) < 'ffffffff' THEN
                printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '00000000-0000-' || sync_meta.device_id
            ELSE
                'ffffffffffffffff-ffff-' || sync_meta.device_id
        END
        FROM (SELECT printf('%016x', max(0, CAST(ROUND(unixepoch('subsec') * 1000) AS INTEGER))) AS now_hex)
    )
    WHERE id = 1;
    INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
    VALUES ('asset_group_themes', json_object('group_id', NEW.group_id, 'theme_id', NEW.theme_id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'asset_group_themes',
        json_object('group_id', NEW.group_id, 'theme_id', NEW.theme_id),
        'update',
        json_object('group_id', NEW.group_id, 'theme_id', NEW.theme_id),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_asset_group_themes_ad
AFTER DELETE ON asset_group_themes
WHEN (SELECT suppress_triggers FROM sync_control WHERE id = 1) = 0
BEGIN
    UPDATE sync_meta
    SET last_hlc = (
        SELECT CASE
            WHEN now_hex > lower(substr(sync_meta.last_hlc, 1, 16)) THEN
                now_hex || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 18, 4)) < 'ffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 16)) || '-' || printf(
                    '%04x',
                    (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 18, 1))) - 1) * 4096
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 19, 1))) - 1) * 256
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 20, 1))) - 1) * 16
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 21, 1))) - 1)
                    + 1
                ) || '-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 9, 8)) < 'ffffffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 8)) || printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 1, 8)) < 'ffffffff' THEN
                printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '00000000-0000-' || sync_meta.device_id
            ELSE
                'ffffffffffffffff-ffff-' || sync_meta.device_id
        END
        FROM (SELECT printf('%016x', max(0, CAST(ROUND(unixepoch('subsec') * 1000) AS INTEGER))) AS now_hex)
    )
    WHERE id = 1;
    INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
    VALUES ('asset_group_themes', json_object('group_id', OLD.group_id, 'theme_id', OLD.theme_id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 1)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'asset_group_themes',
        json_object('group_id', OLD.group_id, 'theme_id', OLD.theme_id),
        'delete',
        NULL,
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

-- Triggers for asset_group_tags
CREATE TRIGGER IF NOT EXISTS trg_sync_asset_group_tags_ai
AFTER INSERT ON asset_group_tags
WHEN (SELECT suppress_triggers FROM sync_control WHERE id = 1) = 0
BEGIN
    UPDATE sync_meta
    SET last_hlc = (
        SELECT CASE
            WHEN now_hex > lower(substr(sync_meta.last_hlc, 1, 16)) THEN
                now_hex || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 18, 4)) < 'ffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 16)) || '-' || printf(
                    '%04x',
                    (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 18, 1))) - 1) * 4096
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 19, 1))) - 1) * 256
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 20, 1))) - 1) * 16
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 21, 1))) - 1)
                    + 1
                ) || '-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 9, 8)) < 'ffffffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 8)) || printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 1, 8)) < 'ffffffff' THEN
                printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '00000000-0000-' || sync_meta.device_id
            ELSE
                'ffffffffffffffff-ffff-' || sync_meta.device_id
        END
        FROM (SELECT printf('%016x', max(0, CAST(ROUND(unixepoch('subsec') * 1000) AS INTEGER))) AS now_hex)
    )
    WHERE id = 1;
    INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
    VALUES ('asset_group_tags', json_object('group_id', NEW.group_id, 'tag_id', NEW.tag_id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'asset_group_tags',
        json_object('group_id', NEW.group_id, 'tag_id', NEW.tag_id),
        'insert',
        json_object('group_id', NEW.group_id, 'tag_id', NEW.tag_id),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_asset_group_tags_au
AFTER UPDATE ON asset_group_tags
WHEN (SELECT suppress_triggers FROM sync_control WHERE id = 1) = 0
BEGIN
    UPDATE sync_meta
    SET last_hlc = (
        SELECT CASE
            WHEN now_hex > lower(substr(sync_meta.last_hlc, 1, 16)) THEN
                now_hex || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 18, 4)) < 'ffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 16)) || '-' || printf(
                    '%04x',
                    (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 18, 1))) - 1) * 4096
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 19, 1))) - 1) * 256
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 20, 1))) - 1) * 16
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 21, 1))) - 1)
                    + 1
                ) || '-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 9, 8)) < 'ffffffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 8)) || printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 1, 8)) < 'ffffffff' THEN
                printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '00000000-0000-' || sync_meta.device_id
            ELSE
                'ffffffffffffffff-ffff-' || sync_meta.device_id
        END
        FROM (SELECT printf('%016x', max(0, CAST(ROUND(unixepoch('subsec') * 1000) AS INTEGER))) AS now_hex)
    )
    WHERE id = 1;
    INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
    VALUES ('asset_group_tags', json_object('group_id', NEW.group_id, 'tag_id', NEW.tag_id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'asset_group_tags',
        json_object('group_id', NEW.group_id, 'tag_id', NEW.tag_id),
        'update',
        json_object('group_id', NEW.group_id, 'tag_id', NEW.tag_id),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_asset_group_tags_ad
AFTER DELETE ON asset_group_tags
WHEN (SELECT suppress_triggers FROM sync_control WHERE id = 1) = 0
BEGIN
    UPDATE sync_meta
    SET last_hlc = (
        SELECT CASE
            WHEN now_hex > lower(substr(sync_meta.last_hlc, 1, 16)) THEN
                now_hex || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 18, 4)) < 'ffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 16)) || '-' || printf(
                    '%04x',
                    (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 18, 1))) - 1) * 4096
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 19, 1))) - 1) * 256
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 20, 1))) - 1) * 16
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 21, 1))) - 1)
                    + 1
                ) || '-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 9, 8)) < 'ffffffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 8)) || printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 1, 8)) < 'ffffffff' THEN
                printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '00000000-0000-' || sync_meta.device_id
            ELSE
                'ffffffffffffffff-ffff-' || sync_meta.device_id
        END
        FROM (SELECT printf('%016x', max(0, CAST(ROUND(unixepoch('subsec') * 1000) AS INTEGER))) AS now_hex)
    )
    WHERE id = 1;
    INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
    VALUES ('asset_group_tags', json_object('group_id', OLD.group_id, 'tag_id', OLD.tag_id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 1)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'asset_group_tags',
        json_object('group_id', OLD.group_id, 'tag_id', OLD.tag_id),
        'delete',
        NULL,
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

-- Triggers for lesson_asset_groups
CREATE TRIGGER IF NOT EXISTS trg_sync_lesson_asset_groups_ai
AFTER INSERT ON lesson_asset_groups
WHEN (SELECT suppress_triggers FROM sync_control WHERE id = 1) = 0
BEGIN
    UPDATE sync_meta
    SET last_hlc = (
        SELECT CASE
            WHEN now_hex > lower(substr(sync_meta.last_hlc, 1, 16)) THEN
                now_hex || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 18, 4)) < 'ffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 16)) || '-' || printf(
                    '%04x',
                    (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 18, 1))) - 1) * 4096
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 19, 1))) - 1) * 256
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 20, 1))) - 1) * 16
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 21, 1))) - 1)
                    + 1
                ) || '-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 9, 8)) < 'ffffffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 8)) || printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 1, 8)) < 'ffffffff' THEN
                printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '00000000-0000-' || sync_meta.device_id
            ELSE
                'ffffffffffffffff-ffff-' || sync_meta.device_id
        END
        FROM (SELECT printf('%016x', max(0, CAST(ROUND(unixepoch('subsec') * 1000) AS INTEGER))) AS now_hex)
    )
    WHERE id = 1;
    INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
    VALUES ('lesson_asset_groups', json_object('group_id', NEW.group_id, 'lesson_id', NEW.lesson_id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'lesson_asset_groups',
        json_object('group_id', NEW.group_id, 'lesson_id', NEW.lesson_id),
        'insert',
        json_object('lesson_id', NEW.lesson_id, 'group_id', NEW.group_id, 'sort_order', NEW.sort_order, 'created_at', NEW.created_at),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_lesson_asset_groups_au
AFTER UPDATE ON lesson_asset_groups
WHEN (SELECT suppress_triggers FROM sync_control WHERE id = 1) = 0
BEGIN
    UPDATE sync_meta
    SET last_hlc = (
        SELECT CASE
            WHEN now_hex > lower(substr(sync_meta.last_hlc, 1, 16)) THEN
                now_hex || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 18, 4)) < 'ffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 16)) || '-' || printf(
                    '%04x',
                    (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 18, 1))) - 1) * 4096
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 19, 1))) - 1) * 256
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 20, 1))) - 1) * 16
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 21, 1))) - 1)
                    + 1
                ) || '-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 9, 8)) < 'ffffffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 8)) || printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 1, 8)) < 'ffffffff' THEN
                printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '00000000-0000-' || sync_meta.device_id
            ELSE
                'ffffffffffffffff-ffff-' || sync_meta.device_id
        END
        FROM (SELECT printf('%016x', max(0, CAST(ROUND(unixepoch('subsec') * 1000) AS INTEGER))) AS now_hex)
    )
    WHERE id = 1;
    INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
    VALUES ('lesson_asset_groups', json_object('group_id', NEW.group_id, 'lesson_id', NEW.lesson_id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'lesson_asset_groups',
        json_object('group_id', NEW.group_id, 'lesson_id', NEW.lesson_id),
        'update',
        json_object('lesson_id', NEW.lesson_id, 'group_id', NEW.group_id, 'sort_order', NEW.sort_order, 'created_at', NEW.created_at),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_lesson_asset_groups_ad
AFTER DELETE ON lesson_asset_groups
WHEN (SELECT suppress_triggers FROM sync_control WHERE id = 1) = 0
BEGIN
    UPDATE sync_meta
    SET last_hlc = (
        SELECT CASE
            WHEN now_hex > lower(substr(sync_meta.last_hlc, 1, 16)) THEN
                now_hex || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 18, 4)) < 'ffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 16)) || '-' || printf(
                    '%04x',
                    (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 18, 1))) - 1) * 4096
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 19, 1))) - 1) * 256
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 20, 1))) - 1) * 16
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 21, 1))) - 1)
                    + 1
                ) || '-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 9, 8)) < 'ffffffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 8)) || printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 1, 8)) < 'ffffffff' THEN
                printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '00000000-0000-' || sync_meta.device_id
            ELSE
                'ffffffffffffffff-ffff-' || sync_meta.device_id
        END
        FROM (SELECT printf('%016x', max(0, CAST(ROUND(unixepoch('subsec') * 1000) AS INTEGER))) AS now_hex)
    )
    WHERE id = 1;
    INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
    VALUES ('lesson_asset_groups', json_object('group_id', OLD.group_id, 'lesson_id', OLD.lesson_id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 1)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'lesson_asset_groups',
        json_object('group_id', OLD.group_id, 'lesson_id', OLD.lesson_id),
        'delete',
        NULL,
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

-- Triggers for schedule_template_config
CREATE TRIGGER IF NOT EXISTS trg_sync_schedule_template_config_ai
AFTER INSERT ON schedule_template_config
WHEN (SELECT suppress_triggers FROM sync_control WHERE id = 1) = 0
BEGIN
    UPDATE sync_meta
    SET last_hlc = (
        SELECT CASE
            WHEN now_hex > lower(substr(sync_meta.last_hlc, 1, 16)) THEN
                now_hex || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 18, 4)) < 'ffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 16)) || '-' || printf(
                    '%04x',
                    (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 18, 1))) - 1) * 4096
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 19, 1))) - 1) * 256
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 20, 1))) - 1) * 16
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 21, 1))) - 1)
                    + 1
                ) || '-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 9, 8)) < 'ffffffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 8)) || printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 1, 8)) < 'ffffffff' THEN
                printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '00000000-0000-' || sync_meta.device_id
            ELSE
                'ffffffffffffffff-ffff-' || sync_meta.device_id
        END
        FROM (SELECT printf('%016x', max(0, CAST(ROUND(unixepoch('subsec') * 1000) AS INTEGER))) AS now_hex)
    )
    WHERE id = 1;
    INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
    VALUES ('schedule_template_config', json_object('id', NEW.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'schedule_template_config',
        json_object('id', NEW.id),
        'insert',
        json_object('id', NEW.id, 'active_weekdays', NEW.active_weekdays, 'updated_at', NEW.updated_at),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_schedule_template_config_au
AFTER UPDATE ON schedule_template_config
WHEN (SELECT suppress_triggers FROM sync_control WHERE id = 1) = 0
BEGIN
    UPDATE sync_meta
    SET last_hlc = (
        SELECT CASE
            WHEN now_hex > lower(substr(sync_meta.last_hlc, 1, 16)) THEN
                now_hex || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 18, 4)) < 'ffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 16)) || '-' || printf(
                    '%04x',
                    (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 18, 1))) - 1) * 4096
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 19, 1))) - 1) * 256
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 20, 1))) - 1) * 16
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 21, 1))) - 1)
                    + 1
                ) || '-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 9, 8)) < 'ffffffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 8)) || printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 1, 8)) < 'ffffffff' THEN
                printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '00000000-0000-' || sync_meta.device_id
            ELSE
                'ffffffffffffffff-ffff-' || sync_meta.device_id
        END
        FROM (SELECT printf('%016x', max(0, CAST(ROUND(unixepoch('subsec') * 1000) AS INTEGER))) AS now_hex)
    )
    WHERE id = 1;
    INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
    VALUES ('schedule_template_config', json_object('id', NEW.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'schedule_template_config',
        json_object('id', NEW.id),
        'update',
        json_object('id', NEW.id, 'active_weekdays', NEW.active_weekdays, 'updated_at', NEW.updated_at),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_schedule_template_config_ad
AFTER DELETE ON schedule_template_config
WHEN (SELECT suppress_triggers FROM sync_control WHERE id = 1) = 0
BEGIN
    UPDATE sync_meta
    SET last_hlc = (
        SELECT CASE
            WHEN now_hex > lower(substr(sync_meta.last_hlc, 1, 16)) THEN
                now_hex || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 18, 4)) < 'ffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 16)) || '-' || printf(
                    '%04x',
                    (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 18, 1))) - 1) * 4096
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 19, 1))) - 1) * 256
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 20, 1))) - 1) * 16
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 21, 1))) - 1)
                    + 1
                ) || '-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 9, 8)) < 'ffffffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 8)) || printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 1, 8)) < 'ffffffff' THEN
                printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '00000000-0000-' || sync_meta.device_id
            ELSE
                'ffffffffffffffff-ffff-' || sync_meta.device_id
        END
        FROM (SELECT printf('%016x', max(0, CAST(ROUND(unixepoch('subsec') * 1000) AS INTEGER))) AS now_hex)
    )
    WHERE id = 1;
    INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
    VALUES ('schedule_template_config', json_object('id', OLD.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 1)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'schedule_template_config',
        json_object('id', OLD.id),
        'delete',
        NULL,
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

-- Triggers for schedule_template_rows
CREATE TRIGGER IF NOT EXISTS trg_sync_schedule_template_rows_ai
AFTER INSERT ON schedule_template_rows
WHEN (SELECT suppress_triggers FROM sync_control WHERE id = 1) = 0
BEGIN
    UPDATE sync_meta
    SET last_hlc = (
        SELECT CASE
            WHEN now_hex > lower(substr(sync_meta.last_hlc, 1, 16)) THEN
                now_hex || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 18, 4)) < 'ffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 16)) || '-' || printf(
                    '%04x',
                    (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 18, 1))) - 1) * 4096
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 19, 1))) - 1) * 256
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 20, 1))) - 1) * 16
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 21, 1))) - 1)
                    + 1
                ) || '-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 9, 8)) < 'ffffffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 8)) || printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 1, 8)) < 'ffffffff' THEN
                printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '00000000-0000-' || sync_meta.device_id
            ELSE
                'ffffffffffffffff-ffff-' || sync_meta.device_id
        END
        FROM (SELECT printf('%016x', max(0, CAST(ROUND(unixepoch('subsec') * 1000) AS INTEGER))) AS now_hex)
    )
    WHERE id = 1;
    INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
    VALUES ('schedule_template_rows', json_object('id', NEW.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'schedule_template_rows',
        json_object('id', NEW.id),
        'insert',
        json_object('id', NEW.id, 'start_time', NEW.start_time, 'end_time', NEW.end_time, 'default_label', NEW.default_label, 'sort_order', NEW.sort_order, 'created_at', NEW.created_at, 'updated_at', NEW.updated_at),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_schedule_template_rows_au
AFTER UPDATE ON schedule_template_rows
WHEN (SELECT suppress_triggers FROM sync_control WHERE id = 1) = 0
BEGIN
    UPDATE sync_meta
    SET last_hlc = (
        SELECT CASE
            WHEN now_hex > lower(substr(sync_meta.last_hlc, 1, 16)) THEN
                now_hex || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 18, 4)) < 'ffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 16)) || '-' || printf(
                    '%04x',
                    (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 18, 1))) - 1) * 4096
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 19, 1))) - 1) * 256
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 20, 1))) - 1) * 16
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 21, 1))) - 1)
                    + 1
                ) || '-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 9, 8)) < 'ffffffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 8)) || printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 1, 8)) < 'ffffffff' THEN
                printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '00000000-0000-' || sync_meta.device_id
            ELSE
                'ffffffffffffffff-ffff-' || sync_meta.device_id
        END
        FROM (SELECT printf('%016x', max(0, CAST(ROUND(unixepoch('subsec') * 1000) AS INTEGER))) AS now_hex)
    )
    WHERE id = 1;
    INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
    VALUES ('schedule_template_rows', json_object('id', NEW.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'schedule_template_rows',
        json_object('id', NEW.id),
        'update',
        json_object('id', NEW.id, 'start_time', NEW.start_time, 'end_time', NEW.end_time, 'default_label', NEW.default_label, 'sort_order', NEW.sort_order, 'created_at', NEW.created_at, 'updated_at', NEW.updated_at),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_schedule_template_rows_ad
AFTER DELETE ON schedule_template_rows
WHEN (SELECT suppress_triggers FROM sync_control WHERE id = 1) = 0
BEGIN
    UPDATE sync_meta
    SET last_hlc = (
        SELECT CASE
            WHEN now_hex > lower(substr(sync_meta.last_hlc, 1, 16)) THEN
                now_hex || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 18, 4)) < 'ffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 16)) || '-' || printf(
                    '%04x',
                    (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 18, 1))) - 1) * 4096
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 19, 1))) - 1) * 256
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 20, 1))) - 1) * 16
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 21, 1))) - 1)
                    + 1
                ) || '-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 9, 8)) < 'ffffffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 8)) || printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 1, 8)) < 'ffffffff' THEN
                printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '00000000-0000-' || sync_meta.device_id
            ELSE
                'ffffffffffffffff-ffff-' || sync_meta.device_id
        END
        FROM (SELECT printf('%016x', max(0, CAST(ROUND(unixepoch('subsec') * 1000) AS INTEGER))) AS now_hex)
    )
    WHERE id = 1;
    INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
    VALUES ('schedule_template_rows', json_object('id', OLD.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 1)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'schedule_template_rows',
        json_object('id', OLD.id),
        'delete',
        NULL,
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

-- Triggers for schedule_template_slots
CREATE TRIGGER IF NOT EXISTS trg_sync_schedule_template_slots_ai
AFTER INSERT ON schedule_template_slots
WHEN (SELECT suppress_triggers FROM sync_control WHERE id = 1) = 0
BEGIN
    UPDATE sync_meta
    SET last_hlc = (
        SELECT CASE
            WHEN now_hex > lower(substr(sync_meta.last_hlc, 1, 16)) THEN
                now_hex || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 18, 4)) < 'ffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 16)) || '-' || printf(
                    '%04x',
                    (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 18, 1))) - 1) * 4096
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 19, 1))) - 1) * 256
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 20, 1))) - 1) * 16
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 21, 1))) - 1)
                    + 1
                ) || '-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 9, 8)) < 'ffffffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 8)) || printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 1, 8)) < 'ffffffff' THEN
                printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '00000000-0000-' || sync_meta.device_id
            ELSE
                'ffffffffffffffff-ffff-' || sync_meta.device_id
        END
        FROM (SELECT printf('%016x', max(0, CAST(ROUND(unixepoch('subsec') * 1000) AS INTEGER))) AS now_hex)
    )
    WHERE id = 1;
    INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
    VALUES ('schedule_template_slots', json_object('template_row_id', NEW.template_row_id, 'weekday', NEW.weekday), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'schedule_template_slots',
        json_object('template_row_id', NEW.template_row_id, 'weekday', NEW.weekday),
        'insert',
        json_object('template_row_id', NEW.template_row_id, 'weekday', NEW.weekday, 'label_override', NEW.label_override, 'no_plan_needed', NEW.no_plan_needed),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_schedule_template_slots_au
AFTER UPDATE ON schedule_template_slots
WHEN (SELECT suppress_triggers FROM sync_control WHERE id = 1) = 0
BEGIN
    UPDATE sync_meta
    SET last_hlc = (
        SELECT CASE
            WHEN now_hex > lower(substr(sync_meta.last_hlc, 1, 16)) THEN
                now_hex || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 18, 4)) < 'ffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 16)) || '-' || printf(
                    '%04x',
                    (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 18, 1))) - 1) * 4096
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 19, 1))) - 1) * 256
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 20, 1))) - 1) * 16
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 21, 1))) - 1)
                    + 1
                ) || '-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 9, 8)) < 'ffffffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 8)) || printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 1, 8)) < 'ffffffff' THEN
                printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '00000000-0000-' || sync_meta.device_id
            ELSE
                'ffffffffffffffff-ffff-' || sync_meta.device_id
        END
        FROM (SELECT printf('%016x', max(0, CAST(ROUND(unixepoch('subsec') * 1000) AS INTEGER))) AS now_hex)
    )
    WHERE id = 1;
    INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
    VALUES ('schedule_template_slots', json_object('template_row_id', NEW.template_row_id, 'weekday', NEW.weekday), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'schedule_template_slots',
        json_object('template_row_id', NEW.template_row_id, 'weekday', NEW.weekday),
        'update',
        json_object('template_row_id', NEW.template_row_id, 'weekday', NEW.weekday, 'label_override', NEW.label_override, 'no_plan_needed', NEW.no_plan_needed),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_schedule_template_slots_ad
AFTER DELETE ON schedule_template_slots
WHEN (SELECT suppress_triggers FROM sync_control WHERE id = 1) = 0
BEGIN
    UPDATE sync_meta
    SET last_hlc = (
        SELECT CASE
            WHEN now_hex > lower(substr(sync_meta.last_hlc, 1, 16)) THEN
                now_hex || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 18, 4)) < 'ffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 16)) || '-' || printf(
                    '%04x',
                    (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 18, 1))) - 1) * 4096
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 19, 1))) - 1) * 256
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 20, 1))) - 1) * 16
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 21, 1))) - 1)
                    + 1
                ) || '-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 9, 8)) < 'ffffffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 8)) || printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 1, 8)) < 'ffffffff' THEN
                printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '00000000-0000-' || sync_meta.device_id
            ELSE
                'ffffffffffffffff-ffff-' || sync_meta.device_id
        END
        FROM (SELECT printf('%016x', max(0, CAST(ROUND(unixepoch('subsec') * 1000) AS INTEGER))) AS now_hex)
    )
    WHERE id = 1;
    INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
    VALUES ('schedule_template_slots', json_object('template_row_id', OLD.template_row_id, 'weekday', OLD.weekday), (SELECT last_hlc FROM sync_meta WHERE id = 1), 1)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'schedule_template_slots',
        json_object('template_row_id', OLD.template_row_id, 'weekday', OLD.weekday),
        'delete',
        NULL,
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

-- Triggers for timetable_weeks
CREATE TRIGGER IF NOT EXISTS trg_sync_timetable_weeks_ai
AFTER INSERT ON timetable_weeks
WHEN (SELECT suppress_triggers FROM sync_control WHERE id = 1) = 0
BEGIN
    UPDATE sync_meta
    SET last_hlc = (
        SELECT CASE
            WHEN now_hex > lower(substr(sync_meta.last_hlc, 1, 16)) THEN
                now_hex || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 18, 4)) < 'ffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 16)) || '-' || printf(
                    '%04x',
                    (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 18, 1))) - 1) * 4096
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 19, 1))) - 1) * 256
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 20, 1))) - 1) * 16
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 21, 1))) - 1)
                    + 1
                ) || '-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 9, 8)) < 'ffffffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 8)) || printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 1, 8)) < 'ffffffff' THEN
                printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '00000000-0000-' || sync_meta.device_id
            ELSE
                'ffffffffffffffff-ffff-' || sync_meta.device_id
        END
        FROM (SELECT printf('%016x', max(0, CAST(ROUND(unixepoch('subsec') * 1000) AS INTEGER))) AS now_hex)
    )
    WHERE id = 1;
    INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
    VALUES ('timetable_weeks', json_object('week_start_date', NEW.week_start_date), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'timetable_weeks',
        json_object('week_start_date', NEW.week_start_date),
        'insert',
        json_object('week_start_date', NEW.week_start_date, 'note', NEW.note, 'template_fingerprint', NEW.template_fingerprint, 'created_at', NEW.created_at, 'updated_at', NEW.updated_at),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_timetable_weeks_au
AFTER UPDATE ON timetable_weeks
WHEN (SELECT suppress_triggers FROM sync_control WHERE id = 1) = 0
BEGIN
    UPDATE sync_meta
    SET last_hlc = (
        SELECT CASE
            WHEN now_hex > lower(substr(sync_meta.last_hlc, 1, 16)) THEN
                now_hex || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 18, 4)) < 'ffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 16)) || '-' || printf(
                    '%04x',
                    (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 18, 1))) - 1) * 4096
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 19, 1))) - 1) * 256
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 20, 1))) - 1) * 16
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 21, 1))) - 1)
                    + 1
                ) || '-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 9, 8)) < 'ffffffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 8)) || printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 1, 8)) < 'ffffffff' THEN
                printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '00000000-0000-' || sync_meta.device_id
            ELSE
                'ffffffffffffffff-ffff-' || sync_meta.device_id
        END
        FROM (SELECT printf('%016x', max(0, CAST(ROUND(unixepoch('subsec') * 1000) AS INTEGER))) AS now_hex)
    )
    WHERE id = 1;
    INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
    VALUES ('timetable_weeks', json_object('week_start_date', NEW.week_start_date), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'timetable_weeks',
        json_object('week_start_date', NEW.week_start_date),
        'update',
        json_object('week_start_date', NEW.week_start_date, 'note', NEW.note, 'template_fingerprint', NEW.template_fingerprint, 'created_at', NEW.created_at, 'updated_at', NEW.updated_at),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_timetable_weeks_ad
AFTER DELETE ON timetable_weeks
WHEN (SELECT suppress_triggers FROM sync_control WHERE id = 1) = 0
BEGIN
    UPDATE sync_meta
    SET last_hlc = (
        SELECT CASE
            WHEN now_hex > lower(substr(sync_meta.last_hlc, 1, 16)) THEN
                now_hex || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 18, 4)) < 'ffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 16)) || '-' || printf(
                    '%04x',
                    (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 18, 1))) - 1) * 4096
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 19, 1))) - 1) * 256
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 20, 1))) - 1) * 16
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 21, 1))) - 1)
                    + 1
                ) || '-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 9, 8)) < 'ffffffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 8)) || printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 1, 8)) < 'ffffffff' THEN
                printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '00000000-0000-' || sync_meta.device_id
            ELSE
                'ffffffffffffffff-ffff-' || sync_meta.device_id
        END
        FROM (SELECT printf('%016x', max(0, CAST(ROUND(unixepoch('subsec') * 1000) AS INTEGER))) AS now_hex)
    )
    WHERE id = 1;
    INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
    VALUES ('timetable_weeks', json_object('week_start_date', OLD.week_start_date), (SELECT last_hlc FROM sync_meta WHERE id = 1), 1)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'timetable_weeks',
        json_object('week_start_date', OLD.week_start_date),
        'delete',
        NULL,
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

-- Triggers for timetable_week_days
CREATE TRIGGER IF NOT EXISTS trg_sync_timetable_week_days_ai
AFTER INSERT ON timetable_week_days
WHEN (SELECT suppress_triggers FROM sync_control WHERE id = 1) = 0
BEGIN
    UPDATE sync_meta
    SET last_hlc = (
        SELECT CASE
            WHEN now_hex > lower(substr(sync_meta.last_hlc, 1, 16)) THEN
                now_hex || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 18, 4)) < 'ffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 16)) || '-' || printf(
                    '%04x',
                    (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 18, 1))) - 1) * 4096
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 19, 1))) - 1) * 256
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 20, 1))) - 1) * 16
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 21, 1))) - 1)
                    + 1
                ) || '-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 9, 8)) < 'ffffffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 8)) || printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 1, 8)) < 'ffffffff' THEN
                printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '00000000-0000-' || sync_meta.device_id
            ELSE
                'ffffffffffffffff-ffff-' || sync_meta.device_id
        END
        FROM (SELECT printf('%016x', max(0, CAST(ROUND(unixepoch('subsec') * 1000) AS INTEGER))) AS now_hex)
    )
    WHERE id = 1;
    INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
    VALUES ('timetable_week_days', json_object('week_start_date', NEW.week_start_date, 'weekday', NEW.weekday), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'timetable_week_days',
        json_object('week_start_date', NEW.week_start_date, 'weekday', NEW.weekday),
        'insert',
        json_object('week_start_date', NEW.week_start_date, 'weekday', NEW.weekday, 'is_extra_day', NEW.is_extra_day, 'is_day_off', NEW.is_day_off, 'day_off_reason', NEW.day_off_reason),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_timetable_week_days_au
AFTER UPDATE ON timetable_week_days
WHEN (SELECT suppress_triggers FROM sync_control WHERE id = 1) = 0
BEGIN
    UPDATE sync_meta
    SET last_hlc = (
        SELECT CASE
            WHEN now_hex > lower(substr(sync_meta.last_hlc, 1, 16)) THEN
                now_hex || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 18, 4)) < 'ffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 16)) || '-' || printf(
                    '%04x',
                    (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 18, 1))) - 1) * 4096
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 19, 1))) - 1) * 256
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 20, 1))) - 1) * 16
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 21, 1))) - 1)
                    + 1
                ) || '-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 9, 8)) < 'ffffffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 8)) || printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 1, 8)) < 'ffffffff' THEN
                printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '00000000-0000-' || sync_meta.device_id
            ELSE
                'ffffffffffffffff-ffff-' || sync_meta.device_id
        END
        FROM (SELECT printf('%016x', max(0, CAST(ROUND(unixepoch('subsec') * 1000) AS INTEGER))) AS now_hex)
    )
    WHERE id = 1;
    INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
    VALUES ('timetable_week_days', json_object('week_start_date', NEW.week_start_date, 'weekday', NEW.weekday), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'timetable_week_days',
        json_object('week_start_date', NEW.week_start_date, 'weekday', NEW.weekday),
        'update',
        json_object('week_start_date', NEW.week_start_date, 'weekday', NEW.weekday, 'is_extra_day', NEW.is_extra_day, 'is_day_off', NEW.is_day_off, 'day_off_reason', NEW.day_off_reason),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_timetable_week_days_ad
AFTER DELETE ON timetable_week_days
WHEN (SELECT suppress_triggers FROM sync_control WHERE id = 1) = 0
BEGIN
    UPDATE sync_meta
    SET last_hlc = (
        SELECT CASE
            WHEN now_hex > lower(substr(sync_meta.last_hlc, 1, 16)) THEN
                now_hex || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 18, 4)) < 'ffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 16)) || '-' || printf(
                    '%04x',
                    (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 18, 1))) - 1) * 4096
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 19, 1))) - 1) * 256
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 20, 1))) - 1) * 16
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 21, 1))) - 1)
                    + 1
                ) || '-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 9, 8)) < 'ffffffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 8)) || printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 1, 8)) < 'ffffffff' THEN
                printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '00000000-0000-' || sync_meta.device_id
            ELSE
                'ffffffffffffffff-ffff-' || sync_meta.device_id
        END
        FROM (SELECT printf('%016x', max(0, CAST(ROUND(unixepoch('subsec') * 1000) AS INTEGER))) AS now_hex)
    )
    WHERE id = 1;
    INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
    VALUES ('timetable_week_days', json_object('week_start_date', OLD.week_start_date, 'weekday', OLD.weekday), (SELECT last_hlc FROM sync_meta WHERE id = 1), 1)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'timetable_week_days',
        json_object('week_start_date', OLD.week_start_date, 'weekday', OLD.weekday),
        'delete',
        NULL,
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

-- Triggers for timetable_week_rows
CREATE TRIGGER IF NOT EXISTS trg_sync_timetable_week_rows_ai
AFTER INSERT ON timetable_week_rows
WHEN (SELECT suppress_triggers FROM sync_control WHERE id = 1) = 0
BEGIN
    UPDATE sync_meta
    SET last_hlc = (
        SELECT CASE
            WHEN now_hex > lower(substr(sync_meta.last_hlc, 1, 16)) THEN
                now_hex || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 18, 4)) < 'ffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 16)) || '-' || printf(
                    '%04x',
                    (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 18, 1))) - 1) * 4096
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 19, 1))) - 1) * 256
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 20, 1))) - 1) * 16
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 21, 1))) - 1)
                    + 1
                ) || '-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 9, 8)) < 'ffffffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 8)) || printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 1, 8)) < 'ffffffff' THEN
                printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '00000000-0000-' || sync_meta.device_id
            ELSE
                'ffffffffffffffff-ffff-' || sync_meta.device_id
        END
        FROM (SELECT printf('%016x', max(0, CAST(ROUND(unixepoch('subsec') * 1000) AS INTEGER))) AS now_hex)
    )
    WHERE id = 1;
    INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
    VALUES ('timetable_week_rows', json_object('id', NEW.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'timetable_week_rows',
        json_object('id', NEW.id),
        'insert',
        json_object('id', NEW.id, 'week_start_date', NEW.week_start_date, 'source_template_row_id', NEW.source_template_row_id, 'start_time', NEW.start_time, 'end_time', NEW.end_time, 'default_label', NEW.default_label, 'sort_order', NEW.sort_order, 'is_hidden', NEW.is_hidden, 'created_at', NEW.created_at, 'updated_at', NEW.updated_at),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_timetable_week_rows_au
AFTER UPDATE ON timetable_week_rows
WHEN (SELECT suppress_triggers FROM sync_control WHERE id = 1) = 0
BEGIN
    UPDATE sync_meta
    SET last_hlc = (
        SELECT CASE
            WHEN now_hex > lower(substr(sync_meta.last_hlc, 1, 16)) THEN
                now_hex || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 18, 4)) < 'ffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 16)) || '-' || printf(
                    '%04x',
                    (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 18, 1))) - 1) * 4096
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 19, 1))) - 1) * 256
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 20, 1))) - 1) * 16
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 21, 1))) - 1)
                    + 1
                ) || '-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 9, 8)) < 'ffffffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 8)) || printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 1, 8)) < 'ffffffff' THEN
                printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '00000000-0000-' || sync_meta.device_id
            ELSE
                'ffffffffffffffff-ffff-' || sync_meta.device_id
        END
        FROM (SELECT printf('%016x', max(0, CAST(ROUND(unixepoch('subsec') * 1000) AS INTEGER))) AS now_hex)
    )
    WHERE id = 1;
    INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
    VALUES ('timetable_week_rows', json_object('id', NEW.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'timetable_week_rows',
        json_object('id', NEW.id),
        'update',
        json_object('id', NEW.id, 'week_start_date', NEW.week_start_date, 'source_template_row_id', NEW.source_template_row_id, 'start_time', NEW.start_time, 'end_time', NEW.end_time, 'default_label', NEW.default_label, 'sort_order', NEW.sort_order, 'is_hidden', NEW.is_hidden, 'created_at', NEW.created_at, 'updated_at', NEW.updated_at),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_timetable_week_rows_ad
AFTER DELETE ON timetable_week_rows
WHEN (SELECT suppress_triggers FROM sync_control WHERE id = 1) = 0
BEGIN
    UPDATE sync_meta
    SET last_hlc = (
        SELECT CASE
            WHEN now_hex > lower(substr(sync_meta.last_hlc, 1, 16)) THEN
                now_hex || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 18, 4)) < 'ffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 16)) || '-' || printf(
                    '%04x',
                    (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 18, 1))) - 1) * 4096
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 19, 1))) - 1) * 256
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 20, 1))) - 1) * 16
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 21, 1))) - 1)
                    + 1
                ) || '-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 9, 8)) < 'ffffffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 8)) || printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 1, 8)) < 'ffffffff' THEN
                printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '00000000-0000-' || sync_meta.device_id
            ELSE
                'ffffffffffffffff-ffff-' || sync_meta.device_id
        END
        FROM (SELECT printf('%016x', max(0, CAST(ROUND(unixepoch('subsec') * 1000) AS INTEGER))) AS now_hex)
    )
    WHERE id = 1;
    INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
    VALUES ('timetable_week_rows', json_object('id', OLD.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 1)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'timetable_week_rows',
        json_object('id', OLD.id),
        'delete',
        NULL,
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

-- Triggers for timetable_week_slots
CREATE TRIGGER IF NOT EXISTS trg_sync_timetable_week_slots_ai
AFTER INSERT ON timetable_week_slots
WHEN (SELECT suppress_triggers FROM sync_control WHERE id = 1) = 0
BEGIN
    UPDATE sync_meta
    SET last_hlc = (
        SELECT CASE
            WHEN now_hex > lower(substr(sync_meta.last_hlc, 1, 16)) THEN
                now_hex || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 18, 4)) < 'ffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 16)) || '-' || printf(
                    '%04x',
                    (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 18, 1))) - 1) * 4096
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 19, 1))) - 1) * 256
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 20, 1))) - 1) * 16
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 21, 1))) - 1)
                    + 1
                ) || '-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 9, 8)) < 'ffffffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 8)) || printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 1, 8)) < 'ffffffff' THEN
                printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '00000000-0000-' || sync_meta.device_id
            ELSE
                'ffffffffffffffff-ffff-' || sync_meta.device_id
        END
        FROM (SELECT printf('%016x', max(0, CAST(ROUND(unixepoch('subsec') * 1000) AS INTEGER))) AS now_hex)
    )
    WHERE id = 1;
    INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
    VALUES ('timetable_week_slots', json_object('week_row_id', NEW.week_row_id, 'weekday', NEW.weekday), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'timetable_week_slots',
        json_object('week_row_id', NEW.week_row_id, 'weekday', NEW.weekday),
        'insert',
        json_object('week_row_id', NEW.week_row_id, 'weekday', NEW.weekday, 'base_label', NEW.base_label, 'label_override', NEW.label_override, 'time_override', NEW.time_override, 'base_no_plan_needed', NEW.base_no_plan_needed, 'no_plan_needed_override', NEW.no_plan_needed_override, 'freeform_note', NEW.freeform_note),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_timetable_week_slots_au
AFTER UPDATE ON timetable_week_slots
WHEN (SELECT suppress_triggers FROM sync_control WHERE id = 1) = 0
BEGIN
    UPDATE sync_meta
    SET last_hlc = (
        SELECT CASE
            WHEN now_hex > lower(substr(sync_meta.last_hlc, 1, 16)) THEN
                now_hex || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 18, 4)) < 'ffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 16)) || '-' || printf(
                    '%04x',
                    (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 18, 1))) - 1) * 4096
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 19, 1))) - 1) * 256
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 20, 1))) - 1) * 16
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 21, 1))) - 1)
                    + 1
                ) || '-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 9, 8)) < 'ffffffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 8)) || printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 1, 8)) < 'ffffffff' THEN
                printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '00000000-0000-' || sync_meta.device_id
            ELSE
                'ffffffffffffffff-ffff-' || sync_meta.device_id
        END
        FROM (SELECT printf('%016x', max(0, CAST(ROUND(unixepoch('subsec') * 1000) AS INTEGER))) AS now_hex)
    )
    WHERE id = 1;
    INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
    VALUES ('timetable_week_slots', json_object('week_row_id', NEW.week_row_id, 'weekday', NEW.weekday), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'timetable_week_slots',
        json_object('week_row_id', NEW.week_row_id, 'weekday', NEW.weekday),
        'update',
        json_object('week_row_id', NEW.week_row_id, 'weekday', NEW.weekday, 'base_label', NEW.base_label, 'label_override', NEW.label_override, 'time_override', NEW.time_override, 'base_no_plan_needed', NEW.base_no_plan_needed, 'no_plan_needed_override', NEW.no_plan_needed_override, 'freeform_note', NEW.freeform_note),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_timetable_week_slots_ad
AFTER DELETE ON timetable_week_slots
WHEN (SELECT suppress_triggers FROM sync_control WHERE id = 1) = 0
BEGIN
    UPDATE sync_meta
    SET last_hlc = (
        SELECT CASE
            WHEN now_hex > lower(substr(sync_meta.last_hlc, 1, 16)) THEN
                now_hex || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 18, 4)) < 'ffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 16)) || '-' || printf(
                    '%04x',
                    (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 18, 1))) - 1) * 4096
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 19, 1))) - 1) * 256
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 20, 1))) - 1) * 16
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 21, 1))) - 1)
                    + 1
                ) || '-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 9, 8)) < 'ffffffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 8)) || printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 1, 8)) < 'ffffffff' THEN
                printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '00000000-0000-' || sync_meta.device_id
            ELSE
                'ffffffffffffffff-ffff-' || sync_meta.device_id
        END
        FROM (SELECT printf('%016x', max(0, CAST(ROUND(unixepoch('subsec') * 1000) AS INTEGER))) AS now_hex)
    )
    WHERE id = 1;
    INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
    VALUES ('timetable_week_slots', json_object('week_row_id', OLD.week_row_id, 'weekday', OLD.weekday), (SELECT last_hlc FROM sync_meta WHERE id = 1), 1)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'timetable_week_slots',
        json_object('week_row_id', OLD.week_row_id, 'weekday', OLD.weekday),
        'delete',
        NULL,
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

-- Triggers for timetable_slot_items
CREATE TRIGGER IF NOT EXISTS trg_sync_timetable_slot_items_ai
AFTER INSERT ON timetable_slot_items
WHEN (SELECT suppress_triggers FROM sync_control WHERE id = 1) = 0
BEGIN
    UPDATE sync_meta
    SET last_hlc = (
        SELECT CASE
            WHEN now_hex > lower(substr(sync_meta.last_hlc, 1, 16)) THEN
                now_hex || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 18, 4)) < 'ffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 16)) || '-' || printf(
                    '%04x',
                    (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 18, 1))) - 1) * 4096
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 19, 1))) - 1) * 256
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 20, 1))) - 1) * 16
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 21, 1))) - 1)
                    + 1
                ) || '-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 9, 8)) < 'ffffffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 8)) || printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 1, 8)) < 'ffffffff' THEN
                printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '00000000-0000-' || sync_meta.device_id
            ELSE
                'ffffffffffffffff-ffff-' || sync_meta.device_id
        END
        FROM (SELECT printf('%016x', max(0, CAST(ROUND(unixepoch('subsec') * 1000) AS INTEGER))) AS now_hex)
    )
    WHERE id = 1;
    INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
    VALUES ('timetable_slot_items', json_object('id', NEW.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'timetable_slot_items',
        json_object('id', NEW.id),
        'insert',
        json_object('id', NEW.id, 'week_start_date', NEW.week_start_date, 'week_row_id', NEW.week_row_id, 'weekday', NEW.weekday, 'item_kind', NEW.item_kind, 'lesson_id', NEW.lesson_id, 'asset_id', NEW.asset_id, 'asset_group_id', NEW.asset_group_id, 'sort_order', NEW.sort_order, 'created_at', NEW.created_at),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_timetable_slot_items_au
AFTER UPDATE ON timetable_slot_items
WHEN (SELECT suppress_triggers FROM sync_control WHERE id = 1) = 0
BEGIN
    UPDATE sync_meta
    SET last_hlc = (
        SELECT CASE
            WHEN now_hex > lower(substr(sync_meta.last_hlc, 1, 16)) THEN
                now_hex || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 18, 4)) < 'ffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 16)) || '-' || printf(
                    '%04x',
                    (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 18, 1))) - 1) * 4096
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 19, 1))) - 1) * 256
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 20, 1))) - 1) * 16
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 21, 1))) - 1)
                    + 1
                ) || '-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 9, 8)) < 'ffffffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 8)) || printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 1, 8)) < 'ffffffff' THEN
                printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '00000000-0000-' || sync_meta.device_id
            ELSE
                'ffffffffffffffff-ffff-' || sync_meta.device_id
        END
        FROM (SELECT printf('%016x', max(0, CAST(ROUND(unixepoch('subsec') * 1000) AS INTEGER))) AS now_hex)
    )
    WHERE id = 1;
    INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
    VALUES ('timetable_slot_items', json_object('id', NEW.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'timetable_slot_items',
        json_object('id', NEW.id),
        'update',
        json_object('id', NEW.id, 'week_start_date', NEW.week_start_date, 'week_row_id', NEW.week_row_id, 'weekday', NEW.weekday, 'item_kind', NEW.item_kind, 'lesson_id', NEW.lesson_id, 'asset_id', NEW.asset_id, 'asset_group_id', NEW.asset_group_id, 'sort_order', NEW.sort_order, 'created_at', NEW.created_at),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_timetable_slot_items_ad
AFTER DELETE ON timetable_slot_items
WHEN (SELECT suppress_triggers FROM sync_control WHERE id = 1) = 0
BEGIN
    UPDATE sync_meta
    SET last_hlc = (
        SELECT CASE
            WHEN now_hex > lower(substr(sync_meta.last_hlc, 1, 16)) THEN
                now_hex || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 18, 4)) < 'ffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 16)) || '-' || printf(
                    '%04x',
                    (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 18, 1))) - 1) * 4096
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 19, 1))) - 1) * 256
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 20, 1))) - 1) * 16
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 21, 1))) - 1)
                    + 1
                ) || '-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 9, 8)) < 'ffffffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 8)) || printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 1, 8)) < 'ffffffff' THEN
                printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '00000000-0000-' || sync_meta.device_id
            ELSE
                'ffffffffffffffff-ffff-' || sync_meta.device_id
        END
        FROM (SELECT printf('%016x', max(0, CAST(ROUND(unixepoch('subsec') * 1000) AS INTEGER))) AS now_hex)
    )
    WHERE id = 1;
    INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
    VALUES ('timetable_slot_items', json_object('id', OLD.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 1)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'timetable_slot_items',
        json_object('id', OLD.id),
        'delete',
        NULL,
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

-- Triggers for timetable_unscheduled_items
CREATE TRIGGER IF NOT EXISTS trg_sync_timetable_unscheduled_items_ai
AFTER INSERT ON timetable_unscheduled_items
WHEN (SELECT suppress_triggers FROM sync_control WHERE id = 1) = 0
BEGIN
    UPDATE sync_meta
    SET last_hlc = (
        SELECT CASE
            WHEN now_hex > lower(substr(sync_meta.last_hlc, 1, 16)) THEN
                now_hex || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 18, 4)) < 'ffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 16)) || '-' || printf(
                    '%04x',
                    (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 18, 1))) - 1) * 4096
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 19, 1))) - 1) * 256
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 20, 1))) - 1) * 16
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 21, 1))) - 1)
                    + 1
                ) || '-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 9, 8)) < 'ffffffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 8)) || printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 1, 8)) < 'ffffffff' THEN
                printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '00000000-0000-' || sync_meta.device_id
            ELSE
                'ffffffffffffffff-ffff-' || sync_meta.device_id
        END
        FROM (SELECT printf('%016x', max(0, CAST(ROUND(unixepoch('subsec') * 1000) AS INTEGER))) AS now_hex)
    )
    WHERE id = 1;
    INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
    VALUES ('timetable_unscheduled_items', json_object('id', NEW.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'timetable_unscheduled_items',
        json_object('id', NEW.id),
        'insert',
        json_object('id', NEW.id, 'week_start_date', NEW.week_start_date, 'item_kind', NEW.item_kind, 'lesson_id', NEW.lesson_id, 'asset_id', NEW.asset_id, 'asset_group_id', NEW.asset_group_id, 'sort_order', NEW.sort_order, 'created_at', NEW.created_at),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_timetable_unscheduled_items_au
AFTER UPDATE ON timetable_unscheduled_items
WHEN (SELECT suppress_triggers FROM sync_control WHERE id = 1) = 0
BEGIN
    UPDATE sync_meta
    SET last_hlc = (
        SELECT CASE
            WHEN now_hex > lower(substr(sync_meta.last_hlc, 1, 16)) THEN
                now_hex || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 18, 4)) < 'ffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 16)) || '-' || printf(
                    '%04x',
                    (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 18, 1))) - 1) * 4096
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 19, 1))) - 1) * 256
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 20, 1))) - 1) * 16
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 21, 1))) - 1)
                    + 1
                ) || '-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 9, 8)) < 'ffffffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 8)) || printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 1, 8)) < 'ffffffff' THEN
                printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '00000000-0000-' || sync_meta.device_id
            ELSE
                'ffffffffffffffff-ffff-' || sync_meta.device_id
        END
        FROM (SELECT printf('%016x', max(0, CAST(ROUND(unixepoch('subsec') * 1000) AS INTEGER))) AS now_hex)
    )
    WHERE id = 1;
    INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
    VALUES ('timetable_unscheduled_items', json_object('id', NEW.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'timetable_unscheduled_items',
        json_object('id', NEW.id),
        'update',
        json_object('id', NEW.id, 'week_start_date', NEW.week_start_date, 'item_kind', NEW.item_kind, 'lesson_id', NEW.lesson_id, 'asset_id', NEW.asset_id, 'asset_group_id', NEW.asset_group_id, 'sort_order', NEW.sort_order, 'created_at', NEW.created_at),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_timetable_unscheduled_items_ad
AFTER DELETE ON timetable_unscheduled_items
WHEN (SELECT suppress_triggers FROM sync_control WHERE id = 1) = 0
BEGIN
    UPDATE sync_meta
    SET last_hlc = (
        SELECT CASE
            WHEN now_hex > lower(substr(sync_meta.last_hlc, 1, 16)) THEN
                now_hex || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 18, 4)) < 'ffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 16)) || '-' || printf(
                    '%04x',
                    (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 18, 1))) - 1) * 4096
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 19, 1))) - 1) * 256
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 20, 1))) - 1) * 16
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 21, 1))) - 1)
                    + 1
                ) || '-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 9, 8)) < 'ffffffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 8)) || printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 1, 8)) < 'ffffffff' THEN
                printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '00000000-0000-' || sync_meta.device_id
            ELSE
                'ffffffffffffffff-ffff-' || sync_meta.device_id
        END
        FROM (SELECT printf('%016x', max(0, CAST(ROUND(unixepoch('subsec') * 1000) AS INTEGER))) AS now_hex)
    )
    WHERE id = 1;
    INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
    VALUES ('timetable_unscheduled_items', json_object('id', OLD.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 1)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'timetable_unscheduled_items',
        json_object('id', OLD.id),
        'delete',
        NULL,
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

-- Triggers for timetable_week_asset_prep
CREATE TRIGGER IF NOT EXISTS trg_sync_timetable_week_asset_prep_ai
AFTER INSERT ON timetable_week_asset_prep
WHEN (SELECT suppress_triggers FROM sync_control WHERE id = 1) = 0
BEGIN
    UPDATE sync_meta
    SET last_hlc = (
        SELECT CASE
            WHEN now_hex > lower(substr(sync_meta.last_hlc, 1, 16)) THEN
                now_hex || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 18, 4)) < 'ffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 16)) || '-' || printf(
                    '%04x',
                    (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 18, 1))) - 1) * 4096
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 19, 1))) - 1) * 256
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 20, 1))) - 1) * 16
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 21, 1))) - 1)
                    + 1
                ) || '-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 9, 8)) < 'ffffffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 8)) || printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 1, 8)) < 'ffffffff' THEN
                printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '00000000-0000-' || sync_meta.device_id
            ELSE
                'ffffffffffffffff-ffff-' || sync_meta.device_id
        END
        FROM (SELECT printf('%016x', max(0, CAST(ROUND(unixepoch('subsec') * 1000) AS INTEGER))) AS now_hex)
    )
    WHERE id = 1;
    INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
    VALUES ('timetable_week_asset_prep', json_object('asset_id', NEW.asset_id, 'week_start_date', NEW.week_start_date), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'timetable_week_asset_prep',
        json_object('asset_id', NEW.asset_id, 'week_start_date', NEW.week_start_date),
        'insert',
        json_object('week_start_date', NEW.week_start_date, 'asset_id', NEW.asset_id, 'completed_steps_json', NEW.completed_steps_json, 'extra_steps_json', NEW.extra_steps_json, 'removed_steps_json', NEW.removed_steps_json, 'updated_at', NEW.updated_at),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_timetable_week_asset_prep_au
AFTER UPDATE ON timetable_week_asset_prep
WHEN (SELECT suppress_triggers FROM sync_control WHERE id = 1) = 0
BEGIN
    UPDATE sync_meta
    SET last_hlc = (
        SELECT CASE
            WHEN now_hex > lower(substr(sync_meta.last_hlc, 1, 16)) THEN
                now_hex || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 18, 4)) < 'ffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 16)) || '-' || printf(
                    '%04x',
                    (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 18, 1))) - 1) * 4096
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 19, 1))) - 1) * 256
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 20, 1))) - 1) * 16
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 21, 1))) - 1)
                    + 1
                ) || '-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 9, 8)) < 'ffffffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 8)) || printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 1, 8)) < 'ffffffff' THEN
                printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '00000000-0000-' || sync_meta.device_id
            ELSE
                'ffffffffffffffff-ffff-' || sync_meta.device_id
        END
        FROM (SELECT printf('%016x', max(0, CAST(ROUND(unixepoch('subsec') * 1000) AS INTEGER))) AS now_hex)
    )
    WHERE id = 1;
    INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
    VALUES ('timetable_week_asset_prep', json_object('asset_id', NEW.asset_id, 'week_start_date', NEW.week_start_date), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'timetable_week_asset_prep',
        json_object('asset_id', NEW.asset_id, 'week_start_date', NEW.week_start_date),
        'update',
        json_object('week_start_date', NEW.week_start_date, 'asset_id', NEW.asset_id, 'completed_steps_json', NEW.completed_steps_json, 'extra_steps_json', NEW.extra_steps_json, 'removed_steps_json', NEW.removed_steps_json, 'updated_at', NEW.updated_at),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_timetable_week_asset_prep_ad
AFTER DELETE ON timetable_week_asset_prep
WHEN (SELECT suppress_triggers FROM sync_control WHERE id = 1) = 0
BEGIN
    UPDATE sync_meta
    SET last_hlc = (
        SELECT CASE
            WHEN now_hex > lower(substr(sync_meta.last_hlc, 1, 16)) THEN
                now_hex || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 18, 4)) < 'ffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 16)) || '-' || printf(
                    '%04x',
                    (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 18, 1))) - 1) * 4096
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 19, 1))) - 1) * 256
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 20, 1))) - 1) * 16
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 21, 1))) - 1)
                    + 1
                ) || '-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 9, 8)) < 'ffffffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 8)) || printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 1, 8)) < 'ffffffff' THEN
                printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '00000000-0000-' || sync_meta.device_id
            ELSE
                'ffffffffffffffff-ffff-' || sync_meta.device_id
        END
        FROM (SELECT printf('%016x', max(0, CAST(ROUND(unixepoch('subsec') * 1000) AS INTEGER))) AS now_hex)
    )
    WHERE id = 1;
    INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
    VALUES ('timetable_week_asset_prep', json_object('asset_id', OLD.asset_id, 'week_start_date', OLD.week_start_date), (SELECT last_hlc FROM sync_meta WHERE id = 1), 1)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'timetable_week_asset_prep',
        json_object('asset_id', OLD.asset_id, 'week_start_date', OLD.week_start_date),
        'delete',
        NULL,
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

-- Triggers for calendar_events
CREATE TRIGGER IF NOT EXISTS trg_sync_calendar_events_ai
AFTER INSERT ON calendar_events
WHEN (SELECT suppress_triggers FROM sync_control WHERE id = 1) = 0
BEGIN
    UPDATE sync_meta
    SET last_hlc = (
        SELECT CASE
            WHEN now_hex > lower(substr(sync_meta.last_hlc, 1, 16)) THEN
                now_hex || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 18, 4)) < 'ffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 16)) || '-' || printf(
                    '%04x',
                    (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 18, 1))) - 1) * 4096
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 19, 1))) - 1) * 256
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 20, 1))) - 1) * 16
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 21, 1))) - 1)
                    + 1
                ) || '-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 9, 8)) < 'ffffffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 8)) || printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 1, 8)) < 'ffffffff' THEN
                printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '00000000-0000-' || sync_meta.device_id
            ELSE
                'ffffffffffffffff-ffff-' || sync_meta.device_id
        END
        FROM (SELECT printf('%016x', max(0, CAST(ROUND(unixepoch('subsec') * 1000) AS INTEGER))) AS now_hex)
    )
    WHERE id = 1;
    INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
    VALUES ('calendar_events', json_object('id', NEW.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'calendar_events',
        json_object('id', NEW.id),
        'insert',
        json_object('id', NEW.id, 'title', NEW.title, 'start_date', NEW.start_date, 'end_date', NEW.end_date, 'start_time', NEW.start_time, 'end_time', NEW.end_time, 'color', NEW.color, 'notes', NEW.notes, 'created_at', NEW.created_at, 'updated_at', NEW.updated_at),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_calendar_events_au
AFTER UPDATE ON calendar_events
WHEN (SELECT suppress_triggers FROM sync_control WHERE id = 1) = 0
BEGIN
    UPDATE sync_meta
    SET last_hlc = (
        SELECT CASE
            WHEN now_hex > lower(substr(sync_meta.last_hlc, 1, 16)) THEN
                now_hex || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 18, 4)) < 'ffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 16)) || '-' || printf(
                    '%04x',
                    (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 18, 1))) - 1) * 4096
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 19, 1))) - 1) * 256
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 20, 1))) - 1) * 16
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 21, 1))) - 1)
                    + 1
                ) || '-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 9, 8)) < 'ffffffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 8)) || printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 1, 8)) < 'ffffffff' THEN
                printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '00000000-0000-' || sync_meta.device_id
            ELSE
                'ffffffffffffffff-ffff-' || sync_meta.device_id
        END
        FROM (SELECT printf('%016x', max(0, CAST(ROUND(unixepoch('subsec') * 1000) AS INTEGER))) AS now_hex)
    )
    WHERE id = 1;
    INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
    VALUES ('calendar_events', json_object('id', NEW.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'calendar_events',
        json_object('id', NEW.id),
        'update',
        json_object('id', NEW.id, 'title', NEW.title, 'start_date', NEW.start_date, 'end_date', NEW.end_date, 'start_time', NEW.start_time, 'end_time', NEW.end_time, 'color', NEW.color, 'notes', NEW.notes, 'created_at', NEW.created_at, 'updated_at', NEW.updated_at),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_calendar_events_ad
AFTER DELETE ON calendar_events
WHEN (SELECT suppress_triggers FROM sync_control WHERE id = 1) = 0
BEGIN
    UPDATE sync_meta
    SET last_hlc = (
        SELECT CASE
            WHEN now_hex > lower(substr(sync_meta.last_hlc, 1, 16)) THEN
                now_hex || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 18, 4)) < 'ffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 16)) || '-' || printf(
                    '%04x',
                    (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 18, 1))) - 1) * 4096
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 19, 1))) - 1) * 256
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 20, 1))) - 1) * 16
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 21, 1))) - 1)
                    + 1
                ) || '-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 9, 8)) < 'ffffffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 8)) || printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 1, 8)) < 'ffffffff' THEN
                printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '00000000-0000-' || sync_meta.device_id
            ELSE
                'ffffffffffffffff-ffff-' || sync_meta.device_id
        END
        FROM (SELECT printf('%016x', max(0, CAST(ROUND(unixepoch('subsec') * 1000) AS INTEGER))) AS now_hex)
    )
    WHERE id = 1;
    INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
    VALUES ('calendar_events', json_object('id', OLD.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 1)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'calendar_events',
        json_object('id', OLD.id),
        'delete',
        NULL,
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

-- Triggers for calendar_todos
CREATE TRIGGER IF NOT EXISTS trg_sync_calendar_todos_ai
AFTER INSERT ON calendar_todos
WHEN (SELECT suppress_triggers FROM sync_control WHERE id = 1) = 0
BEGIN
    UPDATE sync_meta
    SET last_hlc = (
        SELECT CASE
            WHEN now_hex > lower(substr(sync_meta.last_hlc, 1, 16)) THEN
                now_hex || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 18, 4)) < 'ffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 16)) || '-' || printf(
                    '%04x',
                    (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 18, 1))) - 1) * 4096
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 19, 1))) - 1) * 256
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 20, 1))) - 1) * 16
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 21, 1))) - 1)
                    + 1
                ) || '-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 9, 8)) < 'ffffffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 8)) || printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 1, 8)) < 'ffffffff' THEN
                printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '00000000-0000-' || sync_meta.device_id
            ELSE
                'ffffffffffffffff-ffff-' || sync_meta.device_id
        END
        FROM (SELECT printf('%016x', max(0, CAST(ROUND(unixepoch('subsec') * 1000) AS INTEGER))) AS now_hex)
    )
    WHERE id = 1;
    INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
    VALUES ('calendar_todos', json_object('id', NEW.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'calendar_todos',
        json_object('id', NEW.id),
        'insert',
        json_object('id', NEW.id, 'title', NEW.title, 'notes', NEW.notes, 'due_date', NEW.due_date, 'event_id', NEW.event_id, 'completed_at', NEW.completed_at, 'sort_order', NEW.sort_order, 'created_at', NEW.created_at, 'updated_at', NEW.updated_at),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_calendar_todos_au
AFTER UPDATE ON calendar_todos
WHEN (SELECT suppress_triggers FROM sync_control WHERE id = 1) = 0
BEGIN
    UPDATE sync_meta
    SET last_hlc = (
        SELECT CASE
            WHEN now_hex > lower(substr(sync_meta.last_hlc, 1, 16)) THEN
                now_hex || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 18, 4)) < 'ffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 16)) || '-' || printf(
                    '%04x',
                    (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 18, 1))) - 1) * 4096
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 19, 1))) - 1) * 256
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 20, 1))) - 1) * 16
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 21, 1))) - 1)
                    + 1
                ) || '-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 9, 8)) < 'ffffffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 8)) || printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 1, 8)) < 'ffffffff' THEN
                printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '00000000-0000-' || sync_meta.device_id
            ELSE
                'ffffffffffffffff-ffff-' || sync_meta.device_id
        END
        FROM (SELECT printf('%016x', max(0, CAST(ROUND(unixepoch('subsec') * 1000) AS INTEGER))) AS now_hex)
    )
    WHERE id = 1;
    INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
    VALUES ('calendar_todos', json_object('id', NEW.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'calendar_todos',
        json_object('id', NEW.id),
        'update',
        json_object('id', NEW.id, 'title', NEW.title, 'notes', NEW.notes, 'due_date', NEW.due_date, 'event_id', NEW.event_id, 'completed_at', NEW.completed_at, 'sort_order', NEW.sort_order, 'created_at', NEW.created_at, 'updated_at', NEW.updated_at),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_calendar_todos_ad
AFTER DELETE ON calendar_todos
WHEN (SELECT suppress_triggers FROM sync_control WHERE id = 1) = 0
BEGIN
    UPDATE sync_meta
    SET last_hlc = (
        SELECT CASE
            WHEN now_hex > lower(substr(sync_meta.last_hlc, 1, 16)) THEN
                now_hex || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 18, 4)) < 'ffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 16)) || '-' || printf(
                    '%04x',
                    (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 18, 1))) - 1) * 4096
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 19, 1))) - 1) * 256
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 20, 1))) - 1) * 16
                    + (instr('0123456789abcdef', lower(substr(sync_meta.last_hlc, 21, 1))) - 1)
                    + 1
                ) || '-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 9, 8)) < 'ffffffff' THEN
                lower(substr(sync_meta.last_hlc, 1, 8)) || printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 9, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '-0000-' || sync_meta.device_id
            WHEN lower(substr(sync_meta.last_hlc, 1, 8)) < 'ffffffff' THEN
                printf(
                    '%08x',
                    (
                        (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 1, 1)) - 1) * 268435456
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 2, 1)) - 1) * 16777216
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 3, 1)) - 1) * 1048576
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 4, 1)) - 1) * 65536
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 5, 1)) - 1) * 4096
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 6, 1)) - 1) * 256
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 7, 1)) - 1) * 16
                        + (instr('0123456789abcdef', substr(lower(substr(sync_meta.last_hlc, 1, 8)), 8, 1)) - 1)
                    ) + 1
                ) || '00000000-0000-' || sync_meta.device_id
            ELSE
                'ffffffffffffffff-ffff-' || sync_meta.device_id
        END
        FROM (SELECT printf('%016x', max(0, CAST(ROUND(unixepoch('subsec') * 1000) AS INTEGER))) AS now_hex)
    )
    WHERE id = 1;
    INSERT INTO sync_row_clock (table_name, pk_json, hlc, deleted)
    VALUES ('calendar_todos', json_object('id', OLD.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 1)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'calendar_todos',
        json_object('id', OLD.id),
        'delete',
        NULL,
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;
