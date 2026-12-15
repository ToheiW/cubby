-- 0011_classroom_photo_pruning.sql
-- Additive Classroom Hub photo pruning column (`classroom_photos.file_pruned`)
-- and updated HLC sync triggers carrying `file_pruned` in `row_json` (ADR-0015, ADR-0020).

ALTER TABLE classroom_photos
    ADD COLUMN file_pruned INTEGER NOT NULL DEFAULT 0 CHECK (file_pruned IN (0, 1));

DROP TRIGGER IF EXISTS trg_sync_classroom_photos_ai;
DROP TRIGGER IF EXISTS trg_sync_classroom_photos_au;
DROP TRIGGER IF EXISTS trg_sync_classroom_photos_ad;

-- Triggers for classroom_photos
CREATE TRIGGER IF NOT EXISTS trg_sync_classroom_photos_ai
AFTER INSERT ON classroom_photos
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
    VALUES ('classroom_photos', json_object('id', NEW.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'classroom_photos',
        json_object('id', NEW.id),
        'insert',
        json_object('id', NEW.id, 'activity_id', NEW.activity_id, 'relative_path', NEW.relative_path, 'content_sha256', NEW.content_sha256, 'size_bytes', NEW.size_bytes, 'original_filename', NEW.original_filename, 'captured_at', NEW.captured_at, 'file_pruned', NEW.file_pruned, 'created_at', NEW.created_at, 'updated_at', NEW.updated_at),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_classroom_photos_au
AFTER UPDATE ON classroom_photos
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
    VALUES ('classroom_photos', json_object('id', NEW.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'classroom_photos',
        json_object('id', NEW.id),
        'update',
        json_object('id', NEW.id, 'activity_id', NEW.activity_id, 'relative_path', NEW.relative_path, 'content_sha256', NEW.content_sha256, 'size_bytes', NEW.size_bytes, 'original_filename', NEW.original_filename, 'captured_at', NEW.captured_at, 'file_pruned', NEW.file_pruned, 'created_at', NEW.created_at, 'updated_at', NEW.updated_at),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_classroom_photos_ad
AFTER DELETE ON classroom_photos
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
    VALUES ('classroom_photos', json_object('id', OLD.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 1)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'classroom_photos',
        json_object('id', OLD.id),
        'delete',
        NULL,
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;
