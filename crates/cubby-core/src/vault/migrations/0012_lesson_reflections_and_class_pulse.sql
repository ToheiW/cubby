-- 0012_lesson_reflections_and_class_pulse.sql
-- Lesson Reflections & Class Pulse planning context (ADR-0021, ADR-0015):
--   * `learning_domains.include_in_planning` (starter Self-Help backfilled to 0 with zero
--     outbox churn, then HLC triggers replaced so the flag replicates),
--   * new synced `lesson_reflections` and `class_pulses` tables with HLC sync triggers.

-- ============================================================================
-- Learning Domains: include_in_planning
-- ============================================================================

-- Drop the old triggers first so the column backfill below stays deterministic on every
-- device and emits no sync outbox churn (each peer runs this same migration locally).
DROP TRIGGER IF EXISTS trg_sync_learning_domains_ai;
DROP TRIGGER IF EXISTS trg_sync_learning_domains_au;
DROP TRIGGER IF EXISTS trg_sync_learning_domains_ad;

ALTER TABLE learning_domains
    ADD COLUMN include_in_planning INTEGER NOT NULL DEFAULT 1 CHECK (include_in_planning IN (0, 1));

UPDATE learning_domains
SET include_in_planning = 0
WHERE id = '5f537db0-0c29-5563-8456-6cda29b3ed8a'
   OR LOWER(TRIM(name)) = 'self-help';

-- Triggers for learning_domains
CREATE TRIGGER IF NOT EXISTS trg_sync_learning_domains_ai
AFTER INSERT ON learning_domains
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
    VALUES ('learning_domains', json_object('id', NEW.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'learning_domains',
        json_object('id', NEW.id),
        'insert',
        json_object('id', NEW.id, 'name', NEW.name, 'color_token', NEW.color_token, 'include_in_planning', NEW.include_in_planning, 'created_at', NEW.created_at),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_learning_domains_au
AFTER UPDATE ON learning_domains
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
    VALUES ('learning_domains', json_object('id', NEW.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'learning_domains',
        json_object('id', NEW.id),
        'update',
        json_object('id', NEW.id, 'name', NEW.name, 'color_token', NEW.color_token, 'include_in_planning', NEW.include_in_planning, 'created_at', NEW.created_at),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_learning_domains_ad
AFTER DELETE ON learning_domains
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
    VALUES ('learning_domains', json_object('id', OLD.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 1)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'learning_domains',
        json_object('id', OLD.id),
        'delete',
        NULL,
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

-- ============================================================================
-- Lesson Reflections
-- ============================================================================

CREATE TABLE IF NOT EXISTS lesson_reflections (
    id TEXT PRIMARY KEY,
    lesson_id TEXT NOT NULL REFERENCES lessons(id) ON DELETE CASCADE,
    class_id TEXT REFERENCES classes(id) ON DELETE CASCADE,
    taught_on TEXT NOT NULL CHECK (length(taught_on) = 10),
    signals_json TEXT NOT NULL DEFAULT '[]',
    notes TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_lesson_reflections_lesson_taught_on
    ON lesson_reflections (lesson_id, taught_on DESC, created_at DESC);

CREATE INDEX IF NOT EXISTS idx_lesson_reflections_class_taught_on
    ON lesson_reflections (class_id, taught_on DESC)
    WHERE class_id IS NOT NULL;

-- Triggers for lesson_reflections
CREATE TRIGGER IF NOT EXISTS trg_sync_lesson_reflections_ai
AFTER INSERT ON lesson_reflections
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
    VALUES ('lesson_reflections', json_object('id', NEW.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'lesson_reflections',
        json_object('id', NEW.id),
        'insert',
        json_object('id', NEW.id, 'lesson_id', NEW.lesson_id, 'class_id', NEW.class_id, 'taught_on', NEW.taught_on, 'signals_json', NEW.signals_json, 'notes', NEW.notes, 'created_at', NEW.created_at, 'updated_at', NEW.updated_at),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_lesson_reflections_au
AFTER UPDATE ON lesson_reflections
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
    VALUES ('lesson_reflections', json_object('id', NEW.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'lesson_reflections',
        json_object('id', NEW.id),
        'update',
        json_object('id', NEW.id, 'lesson_id', NEW.lesson_id, 'class_id', NEW.class_id, 'taught_on', NEW.taught_on, 'signals_json', NEW.signals_json, 'notes', NEW.notes, 'created_at', NEW.created_at, 'updated_at', NEW.updated_at),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_lesson_reflections_ad
AFTER DELETE ON lesson_reflections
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
    VALUES ('lesson_reflections', json_object('id', OLD.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 1)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'lesson_reflections',
        json_object('id', OLD.id),
        'delete',
        NULL,
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

-- ============================================================================
-- Class Pulses (1:1 per Class)
-- ============================================================================

CREATE TABLE IF NOT EXISTS class_pulses (
    class_id TEXT PRIMARY KEY REFERENCES classes(id) ON DELETE CASCADE,
    current_theme_id TEXT REFERENCES themes(id) ON DELETE SET NULL,
    theme_focus_note TEXT,
    body_markdown TEXT NOT NULL DEFAULT '',
    teacher_edited INTEGER NOT NULL DEFAULT 0 CHECK (teacher_edited IN (0, 1)),
    last_refreshed_at TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_class_pulses_current_theme_id
    ON class_pulses (current_theme_id)
    WHERE current_theme_id IS NOT NULL;

-- Triggers for class_pulses
CREATE TRIGGER IF NOT EXISTS trg_sync_class_pulses_ai
AFTER INSERT ON class_pulses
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
    VALUES ('class_pulses', json_object('class_id', NEW.class_id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'class_pulses',
        json_object('class_id', NEW.class_id),
        'insert',
        json_object('class_id', NEW.class_id, 'current_theme_id', NEW.current_theme_id, 'theme_focus_note', NEW.theme_focus_note, 'body_markdown', NEW.body_markdown, 'teacher_edited', NEW.teacher_edited, 'last_refreshed_at', NEW.last_refreshed_at, 'created_at', NEW.created_at, 'updated_at', NEW.updated_at),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_class_pulses_au
AFTER UPDATE ON class_pulses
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
    VALUES ('class_pulses', json_object('class_id', NEW.class_id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'class_pulses',
        json_object('class_id', NEW.class_id),
        'update',
        json_object('class_id', NEW.class_id, 'current_theme_id', NEW.current_theme_id, 'theme_focus_note', NEW.theme_focus_note, 'body_markdown', NEW.body_markdown, 'teacher_edited', NEW.teacher_edited, 'last_refreshed_at', NEW.last_refreshed_at, 'created_at', NEW.created_at, 'updated_at', NEW.updated_at),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_class_pulses_ad
AFTER DELETE ON class_pulses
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
    VALUES ('class_pulses', json_object('class_id', OLD.class_id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 1)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'class_pulses',
        json_object('class_id', OLD.class_id),
        'delete',
        NULL,
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;
