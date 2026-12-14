-- 0010_classroom_hub.sql
-- Additive Classroom Hub schema (25 synced Vault tables), pre-seeded deterministic
-- starter Learning Domains, and atomic HLC sync triggers (ADR-0015, ADR-0019).

-- ============================================================================
-- Core Roster & Periods
-- ============================================================================

CREATE TABLE IF NOT EXISTS classes (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL CHECK (length(trim(name)) > 0),
    academic_year TEXT,
    coverage_radar_target INTEGER NOT NULL DEFAULT 3 CHECK (coverage_radar_target >= 1),
    archived INTEGER NOT NULL DEFAULT 0 CHECK (archived IN (0, 1)),
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_classes_archived
    ON classes (archived, name);

CREATE TABLE IF NOT EXISTS students (
    id TEXT PRIMARY KEY,
    class_id TEXT NOT NULL REFERENCES classes(id) ON DELETE CASCADE,
    full_name TEXT NOT NULL CHECK (length(trim(full_name)) > 0),
    short_name TEXT NOT NULL CHECK (length(trim(short_name)) > 0),
    aliases_json TEXT NOT NULL DEFAULT '[]',
    pronouns TEXT,
    avatar_color TEXT NOT NULL DEFAULT 'blue',
    avatar_relative_path TEXT,
    avatar_sha256 TEXT,
    active INTEGER NOT NULL DEFAULT 1 CHECK (active IN (0, 1)),
    face_consent INTEGER NOT NULL DEFAULT 0 CHECK (face_consent IN (0, 1)),
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_students_class_active
    ON students (class_id, active);

CREATE INDEX IF NOT EXISTS idx_students_avatar_sha256
    ON students (avatar_sha256)
    WHERE avatar_sha256 IS NOT NULL;

CREATE TABLE IF NOT EXISTS semesters (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL CHECK (length(trim(name)) > 0),
    start_date TEXT,
    end_date TEXT,
    archived INTEGER NOT NULL DEFAULT 0 CHECK (archived IN (0, 1)),
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    CHECK (start_date IS NULL OR end_date IS NULL OR end_date >= start_date)
);

CREATE INDEX IF NOT EXISTS idx_semesters_archived
    ON semesters (archived, start_date);

-- ============================================================================
-- FieldNotes: Learning Domains, Report Sections, Observations, Reports & Collation
-- ============================================================================

CREATE TABLE IF NOT EXISTS learning_domains (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL UNIQUE COLLATE NOCASE CHECK (length(trim(name)) > 0),
    color_token TEXT NOT NULL DEFAULT 'slate',
    created_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS class_report_sections (
    id TEXT PRIMARY KEY,
    class_id TEXT NOT NULL REFERENCES classes(id) ON DELETE CASCADE,
    name TEXT NOT NULL CHECK (length(trim(name)) > 0),
    sort_order INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_class_report_sections_class_order
    ON class_report_sections (class_id, sort_order);

CREATE TABLE IF NOT EXISTS report_section_domains (
    section_id TEXT NOT NULL REFERENCES class_report_sections(id) ON DELETE CASCADE,
    domain_id TEXT NOT NULL REFERENCES learning_domains(id) ON DELETE CASCADE,
    PRIMARY KEY (section_id, domain_id)
);

CREATE INDEX IF NOT EXISTS idx_report_section_domains_domain_id
    ON report_section_domains (domain_id);

CREATE TABLE IF NOT EXISTS observations (
    id TEXT PRIMARY KEY,
    class_id TEXT NOT NULL REFERENCES classes(id) ON DELETE CASCADE,
    raw_text TEXT NOT NULL DEFAULT '',
    is_quote INTEGER NOT NULL DEFAULT 0 CHECK (is_quote IN (0, 1)),
    is_milestone INTEGER NOT NULL DEFAULT 0 CHECK (is_milestone IN (0, 1)),
    starred INTEGER NOT NULL DEFAULT 0 CHECK (starred IN (0, 1)),
    context_text TEXT,
    observed_at TEXT NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_observations_class_observed_at
    ON observations (class_id, observed_at);

CREATE TABLE IF NOT EXISTS observation_students (
    observation_id TEXT NOT NULL REFERENCES observations(id) ON DELETE CASCADE,
    student_id TEXT NOT NULL REFERENCES students(id) ON DELETE CASCADE,
    PRIMARY KEY (observation_id, student_id)
);

CREATE INDEX IF NOT EXISTS idx_observation_students_student_id
    ON observation_students (student_id);

CREATE TABLE IF NOT EXISTS observation_domains (
    observation_id TEXT NOT NULL REFERENCES observations(id) ON DELETE CASCADE,
    domain_id TEXT NOT NULL REFERENCES learning_domains(id) ON DELETE CASCADE,
    PRIMARY KEY (observation_id, domain_id)
);

CREATE INDEX IF NOT EXISTS idx_observation_domains_domain_id
    ON observation_domains (domain_id);

CREATE TABLE IF NOT EXISTS unsorted_notes (
    id TEXT PRIMARY KEY,
    class_id TEXT NOT NULL REFERENCES classes(id) ON DELETE CASCADE,
    raw_text TEXT NOT NULL DEFAULT '',
    source TEXT NOT NULL DEFAULT 'quick_capture' CHECK (source IN ('quick_capture', 'manual_paste', 'mcp')),
    captured_at TEXT NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_unsorted_notes_class_captured_at
    ON unsorted_notes (class_id, captured_at);

CREATE TABLE IF NOT EXISTS monthly_reports (
    id TEXT PRIMARY KEY,
    class_id TEXT NOT NULL REFERENCES classes(id) ON DELETE CASCADE,
    student_id TEXT NOT NULL REFERENCES students(id) ON DELETE CASCADE,
    period_start TEXT NOT NULL,
    period_end TEXT NOT NULL,
    period_label TEXT,
    status TEXT NOT NULL DEFAULT 'todo' CHECK (status IN ('todo', 'draft', 'done')),
    draft_text TEXT NOT NULL DEFAULT '',
    teacher_edited INTEGER NOT NULL DEFAULT 0 CHECK (teacher_edited IN (0, 1)),
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    CHECK (period_end >= period_start)
);

CREATE INDEX IF NOT EXISTS idx_monthly_reports_class_period
    ON monthly_reports (class_id, period_start, period_end);

CREATE INDEX IF NOT EXISTS idx_monthly_reports_student_period
    ON monthly_reports (student_id, period_end);

CREATE TABLE IF NOT EXISTS report_observations (
    report_id TEXT NOT NULL REFERENCES monthly_reports(id) ON DELETE CASCADE,
    observation_id TEXT NOT NULL REFERENCES observations(id) ON DELETE CASCADE,
    PRIMARY KEY (report_id, observation_id)
);

CREATE INDEX IF NOT EXISTS idx_report_observations_observation_id
    ON report_observations (observation_id);

CREATE TABLE IF NOT EXISTS collation_groups (
    id TEXT PRIMARY KEY,
    monthly_report_id TEXT NOT NULL REFERENCES monthly_reports(id) ON DELETE CASCADE,
    student_id TEXT NOT NULL REFERENCES students(id) ON DELETE CASCADE,
    group_type TEXT NOT NULL CHECK (group_type IN ('progression', 'duplicate_cluster')),
    summary_text TEXT,
    teacher_edited INTEGER NOT NULL DEFAULT 0 CHECK (teacher_edited IN (0, 1)),
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_collation_groups_report_id
    ON collation_groups (monthly_report_id);

CREATE INDEX IF NOT EXISTS idx_collation_groups_student_id
    ON collation_groups (student_id);

CREATE TABLE IF NOT EXISTS collation_group_observations (
    group_id TEXT NOT NULL REFERENCES collation_groups(id) ON DELETE CASCADE,
    observation_id TEXT NOT NULL REFERENCES observations(id) ON DELETE CASCADE,
    PRIMARY KEY (group_id, observation_id)
);

CREATE INDEX IF NOT EXISTS idx_collation_group_observations_observation_id
    ON collation_group_observations (observation_id);

CREATE TABLE IF NOT EXISTS collation_observation_overrides (
    monthly_report_id TEXT NOT NULL REFERENCES monthly_reports(id) ON DELETE CASCADE,
    observation_id TEXT NOT NULL REFERENCES observations(id) ON DELETE CASCADE,
    PRIMARY KEY (monthly_report_id, observation_id)
);

CREATE INDEX IF NOT EXISTS idx_collation_observation_overrides_observation_id
    ON collation_observation_overrides (observation_id);

-- ============================================================================
-- Photo Coverage: Activities, Rosters, Photos, Tags, Face Metadata & Reports
-- ============================================================================

CREATE TABLE IF NOT EXISTS photo_activities (
    id TEXT PRIMARY KEY,
    class_id TEXT NOT NULL REFERENCES classes(id) ON DELETE CASCADE,
    semester_id TEXT NOT NULL REFERENCES semesters(id) ON DELETE CASCADE,
    name TEXT NOT NULL CHECK (length(trim(name)) > 0),
    description TEXT,
    cover_relative_path TEXT,
    cover_sha256 TEXT,
    activity_date TEXT NOT NULL,
    category TEXT CHECK (category IS NULL OR category IN ('english', 'ib', 'art')),
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_photo_activities_class_semester
    ON photo_activities (class_id, semester_id, activity_date);

CREATE INDEX IF NOT EXISTS idx_photo_activities_semester_id
    ON photo_activities (semester_id);

CREATE INDEX IF NOT EXISTS idx_photo_activities_cover_sha256
    ON photo_activities (cover_sha256)
    WHERE cover_sha256 IS NOT NULL;

CREATE TABLE IF NOT EXISTS activity_rosters (
    activity_id TEXT NOT NULL REFERENCES photo_activities(id) ON DELETE CASCADE,
    student_id TEXT NOT NULL REFERENCES students(id) ON DELETE CASCADE,
    photo_count INTEGER NOT NULL DEFAULT 0 CHECK (photo_count >= 0),
    PRIMARY KEY (activity_id, student_id)
);

CREATE INDEX IF NOT EXISTS idx_activity_rosters_student_id
    ON activity_rosters (student_id);

CREATE TABLE IF NOT EXISTS classroom_photos (
    id TEXT PRIMARY KEY,
    activity_id TEXT REFERENCES photo_activities(id) ON DELETE SET NULL,
    relative_path TEXT NOT NULL,
    content_sha256 TEXT NOT NULL,
    size_bytes INTEGER NOT NULL CHECK (size_bytes >= 0),
    original_filename TEXT NOT NULL,
    captured_at TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_classroom_photos_activity_id
    ON classroom_photos (activity_id);

CREATE INDEX IF NOT EXISTS idx_classroom_photos_content_sha256
    ON classroom_photos (content_sha256);

CREATE TABLE IF NOT EXISTS photo_tags (
    photo_id TEXT NOT NULL REFERENCES classroom_photos(id) ON DELETE CASCADE,
    student_id TEXT NOT NULL REFERENCES students(id) ON DELETE CASCADE,
    source TEXT NOT NULL DEFAULT 'manual' CHECK (source IN ('manual', 'face chip', 'review queue', 'backfill', 'was a face tag')),
    face_box_x REAL,
    face_box_y REAL,
    face_box_w REAL,
    face_box_h REAL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    PRIMARY KEY (photo_id, student_id),
    CHECK (
        (face_box_x IS NULL AND face_box_y IS NULL AND face_box_w IS NULL AND face_box_h IS NULL)
        OR (face_box_x IS NOT NULL AND face_box_y IS NOT NULL AND face_box_w IS NOT NULL AND face_box_h IS NOT NULL)
    )
);

CREATE INDEX IF NOT EXISTS idx_photo_tags_student_id
    ON photo_tags (student_id);

CREATE TABLE IF NOT EXISTS face_references (
    id TEXT PRIMARY KEY,
    student_id TEXT NOT NULL REFERENCES students(id) ON DELETE CASCADE,
    photo_id TEXT REFERENCES classroom_photos(id) ON DELETE CASCADE,
    enrolment_relative_path TEXT,
    enrolment_sha256 TEXT,
    enrolment_size_bytes INTEGER CHECK (enrolment_size_bytes IS NULL OR enrolment_size_bytes >= 0),
    box_x REAL NOT NULL,
    box_y REAL NOT NULL,
    box_w REAL NOT NULL,
    box_h REAL NOT NULL,
    added_at TEXT NOT NULL,
    CHECK (
        (
            photo_id IS NOT NULL
            AND enrolment_relative_path IS NULL
            AND enrolment_sha256 IS NULL
            AND enrolment_size_bytes IS NULL
        ) OR (
            photo_id IS NULL
            AND enrolment_relative_path IS NOT NULL
            AND enrolment_sha256 IS NOT NULL
            AND enrolment_size_bytes IS NOT NULL
        )
    )
);

CREATE INDEX IF NOT EXISTS idx_face_references_student_id
    ON face_references (student_id, added_at);

CREATE INDEX IF NOT EXISTS idx_face_references_photo_id
    ON face_references (photo_id)
    WHERE photo_id IS NOT NULL;

CREATE INDEX IF NOT EXISTS idx_face_references_enrolment_sha256
    ON face_references (enrolment_sha256)
    WHERE enrolment_sha256 IS NOT NULL;

CREATE TABLE IF NOT EXISTS face_rejections (
    id TEXT PRIMARY KEY,
    photo_id TEXT NOT NULL REFERENCES classroom_photos(id) ON DELETE CASCADE,
    student_id TEXT NOT NULL REFERENCES students(id) ON DELETE CASCADE,
    box_x REAL NOT NULL,
    box_y REAL NOT NULL,
    box_w REAL NOT NULL,
    box_h REAL NOT NULL,
    created_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_face_rejections_photo_id
    ON face_rejections (photo_id);

CREATE INDEX IF NOT EXISTS idx_face_rejections_student_id
    ON face_rejections (student_id);

CREATE TABLE IF NOT EXISTS face_dismissals (
    id TEXT PRIMARY KEY,
    photo_id TEXT NOT NULL REFERENCES classroom_photos(id) ON DELETE CASCADE,
    box_x REAL NOT NULL,
    box_y REAL NOT NULL,
    box_w REAL NOT NULL,
    box_h REAL NOT NULL,
    created_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_face_dismissals_photo_id
    ON face_dismissals (photo_id);

CREATE TABLE IF NOT EXISTS photo_report_selections (
    student_id TEXT NOT NULL REFERENCES students(id) ON DELETE CASCADE,
    photo_id TEXT NOT NULL REFERENCES classroom_photos(id) ON DELETE CASCADE,
    created_at TEXT NOT NULL,
    PRIMARY KEY (student_id, photo_id)
);

CREATE INDEX IF NOT EXISTS idx_photo_report_selections_photo_id
    ON photo_report_selections (photo_id);

CREATE TABLE IF NOT EXISTS photo_report_done (
    student_id TEXT NOT NULL REFERENCES students(id) ON DELETE CASCADE,
    semester_id TEXT NOT NULL REFERENCES semesters(id) ON DELETE CASCADE,
    signed_off_at TEXT NOT NULL,
    PRIMARY KEY (student_id, semester_id)
);

CREATE INDEX IF NOT EXISTS idx_photo_report_done_semester_id
    ON photo_report_done (semester_id);

CREATE TABLE IF NOT EXISTS photo_report_notices (
    id TEXT PRIMARY KEY,
    message TEXT NOT NULL CHECK (length(trim(message)) > 0),
    created_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_photo_report_notices_created_at
    ON photo_report_notices (created_at);

-- ============================================================================
-- Pre-seed 6 starter Learning Domains BEFORE installing sync triggers so fresh
-- and upgraded Vaults share identical deterministic UUIDv5 IDs with zero outbox churn.
-- Namespace UUID: b6f37e20-6c44-4d9f-9f0c-2c44f5c7e8a1
-- ============================================================================

INSERT OR IGNORE INTO learning_domains (id, name, color_token, created_at) VALUES
    ('5f537db0-0c29-5563-8456-6cda29b3ed8a', 'Self-Help', 'teal', '2026-01-01T00:00:00Z'),
    ('5805aa54-5897-5ae9-8eb3-113501d1e441', 'Social', 'blue', '2026-01-01T00:00:00Z'),
    ('3753e9ee-a2a0-5690-bfdc-e5e00c0d731a', 'Inquiry', 'amber', '2026-01-01T00:00:00Z'),
    ('a9862a85-2085-585c-9df7-d4165a7f718d', 'Language', 'violet', '2026-01-01T00:00:00Z'),
    ('42125dc2-8947-5a05-ad23-a18a4bfec547', 'Motor', 'emerald', '2026-01-01T00:00:00Z'),
    ('763eda1b-1f76-59d8-a136-92abe6c7d7e8', 'Numeracy', 'rose', '2026-01-01T00:00:00Z');

-- Triggers for classes
CREATE TRIGGER IF NOT EXISTS trg_sync_classes_ai
AFTER INSERT ON classes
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
    VALUES ('classes', json_object('id', NEW.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'classes',
        json_object('id', NEW.id),
        'insert',
        json_object('id', NEW.id, 'name', NEW.name, 'academic_year', NEW.academic_year, 'coverage_radar_target', NEW.coverage_radar_target, 'archived', NEW.archived, 'created_at', NEW.created_at, 'updated_at', NEW.updated_at),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_classes_au
AFTER UPDATE ON classes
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
    VALUES ('classes', json_object('id', NEW.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'classes',
        json_object('id', NEW.id),
        'update',
        json_object('id', NEW.id, 'name', NEW.name, 'academic_year', NEW.academic_year, 'coverage_radar_target', NEW.coverage_radar_target, 'archived', NEW.archived, 'created_at', NEW.created_at, 'updated_at', NEW.updated_at),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_classes_ad
AFTER DELETE ON classes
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
    VALUES ('classes', json_object('id', OLD.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 1)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'classes',
        json_object('id', OLD.id),
        'delete',
        NULL,
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

-- Triggers for students
CREATE TRIGGER IF NOT EXISTS trg_sync_students_ai
AFTER INSERT ON students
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
    VALUES ('students', json_object('id', NEW.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'students',
        json_object('id', NEW.id),
        'insert',
        json_object('id', NEW.id, 'class_id', NEW.class_id, 'full_name', NEW.full_name, 'short_name', NEW.short_name, 'aliases_json', NEW.aliases_json, 'pronouns', NEW.pronouns, 'avatar_color', NEW.avatar_color, 'avatar_relative_path', NEW.avatar_relative_path, 'avatar_sha256', NEW.avatar_sha256, 'active', NEW.active, 'face_consent', NEW.face_consent, 'created_at', NEW.created_at, 'updated_at', NEW.updated_at),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_students_au
AFTER UPDATE ON students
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
    VALUES ('students', json_object('id', NEW.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'students',
        json_object('id', NEW.id),
        'update',
        json_object('id', NEW.id, 'class_id', NEW.class_id, 'full_name', NEW.full_name, 'short_name', NEW.short_name, 'aliases_json', NEW.aliases_json, 'pronouns', NEW.pronouns, 'avatar_color', NEW.avatar_color, 'avatar_relative_path', NEW.avatar_relative_path, 'avatar_sha256', NEW.avatar_sha256, 'active', NEW.active, 'face_consent', NEW.face_consent, 'created_at', NEW.created_at, 'updated_at', NEW.updated_at),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_students_ad
AFTER DELETE ON students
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
    VALUES ('students', json_object('id', OLD.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 1)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'students',
        json_object('id', OLD.id),
        'delete',
        NULL,
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

-- Triggers for semesters
CREATE TRIGGER IF NOT EXISTS trg_sync_semesters_ai
AFTER INSERT ON semesters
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
    VALUES ('semesters', json_object('id', NEW.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'semesters',
        json_object('id', NEW.id),
        'insert',
        json_object('id', NEW.id, 'name', NEW.name, 'start_date', NEW.start_date, 'end_date', NEW.end_date, 'archived', NEW.archived, 'created_at', NEW.created_at, 'updated_at', NEW.updated_at),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_semesters_au
AFTER UPDATE ON semesters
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
    VALUES ('semesters', json_object('id', NEW.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'semesters',
        json_object('id', NEW.id),
        'update',
        json_object('id', NEW.id, 'name', NEW.name, 'start_date', NEW.start_date, 'end_date', NEW.end_date, 'archived', NEW.archived, 'created_at', NEW.created_at, 'updated_at', NEW.updated_at),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_semesters_ad
AFTER DELETE ON semesters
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
    VALUES ('semesters', json_object('id', OLD.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 1)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'semesters',
        json_object('id', OLD.id),
        'delete',
        NULL,
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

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
        json_object('id', NEW.id, 'name', NEW.name, 'color_token', NEW.color_token, 'created_at', NEW.created_at),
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
        json_object('id', NEW.id, 'name', NEW.name, 'color_token', NEW.color_token, 'created_at', NEW.created_at),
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

-- Triggers for class_report_sections
CREATE TRIGGER IF NOT EXISTS trg_sync_class_report_sections_ai
AFTER INSERT ON class_report_sections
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
    VALUES ('class_report_sections', json_object('id', NEW.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'class_report_sections',
        json_object('id', NEW.id),
        'insert',
        json_object('id', NEW.id, 'class_id', NEW.class_id, 'name', NEW.name, 'sort_order', NEW.sort_order, 'created_at', NEW.created_at, 'updated_at', NEW.updated_at),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_class_report_sections_au
AFTER UPDATE ON class_report_sections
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
    VALUES ('class_report_sections', json_object('id', NEW.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'class_report_sections',
        json_object('id', NEW.id),
        'update',
        json_object('id', NEW.id, 'class_id', NEW.class_id, 'name', NEW.name, 'sort_order', NEW.sort_order, 'created_at', NEW.created_at, 'updated_at', NEW.updated_at),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_class_report_sections_ad
AFTER DELETE ON class_report_sections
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
    VALUES ('class_report_sections', json_object('id', OLD.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 1)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'class_report_sections',
        json_object('id', OLD.id),
        'delete',
        NULL,
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

-- Triggers for report_section_domains
CREATE TRIGGER IF NOT EXISTS trg_sync_report_section_domains_ai
AFTER INSERT ON report_section_domains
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
    VALUES ('report_section_domains', json_object('domain_id', NEW.domain_id, 'section_id', NEW.section_id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'report_section_domains',
        json_object('domain_id', NEW.domain_id, 'section_id', NEW.section_id),
        'insert',
        json_object('section_id', NEW.section_id, 'domain_id', NEW.domain_id),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_report_section_domains_au
AFTER UPDATE ON report_section_domains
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
    VALUES ('report_section_domains', json_object('domain_id', NEW.domain_id, 'section_id', NEW.section_id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'report_section_domains',
        json_object('domain_id', NEW.domain_id, 'section_id', NEW.section_id),
        'update',
        json_object('section_id', NEW.section_id, 'domain_id', NEW.domain_id),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_report_section_domains_ad
AFTER DELETE ON report_section_domains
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
    VALUES ('report_section_domains', json_object('domain_id', OLD.domain_id, 'section_id', OLD.section_id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 1)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'report_section_domains',
        json_object('domain_id', OLD.domain_id, 'section_id', OLD.section_id),
        'delete',
        NULL,
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

-- Triggers for observations
CREATE TRIGGER IF NOT EXISTS trg_sync_observations_ai
AFTER INSERT ON observations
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
    VALUES ('observations', json_object('id', NEW.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'observations',
        json_object('id', NEW.id),
        'insert',
        json_object('id', NEW.id, 'class_id', NEW.class_id, 'raw_text', NEW.raw_text, 'is_quote', NEW.is_quote, 'is_milestone', NEW.is_milestone, 'starred', NEW.starred, 'context_text', NEW.context_text, 'observed_at', NEW.observed_at, 'created_at', NEW.created_at, 'updated_at', NEW.updated_at),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_observations_au
AFTER UPDATE ON observations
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
    VALUES ('observations', json_object('id', NEW.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'observations',
        json_object('id', NEW.id),
        'update',
        json_object('id', NEW.id, 'class_id', NEW.class_id, 'raw_text', NEW.raw_text, 'is_quote', NEW.is_quote, 'is_milestone', NEW.is_milestone, 'starred', NEW.starred, 'context_text', NEW.context_text, 'observed_at', NEW.observed_at, 'created_at', NEW.created_at, 'updated_at', NEW.updated_at),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_observations_ad
AFTER DELETE ON observations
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
    VALUES ('observations', json_object('id', OLD.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 1)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'observations',
        json_object('id', OLD.id),
        'delete',
        NULL,
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

-- Triggers for observation_students
CREATE TRIGGER IF NOT EXISTS trg_sync_observation_students_ai
AFTER INSERT ON observation_students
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
    VALUES ('observation_students', json_object('observation_id', NEW.observation_id, 'student_id', NEW.student_id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'observation_students',
        json_object('observation_id', NEW.observation_id, 'student_id', NEW.student_id),
        'insert',
        json_object('observation_id', NEW.observation_id, 'student_id', NEW.student_id),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_observation_students_au
AFTER UPDATE ON observation_students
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
    VALUES ('observation_students', json_object('observation_id', NEW.observation_id, 'student_id', NEW.student_id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'observation_students',
        json_object('observation_id', NEW.observation_id, 'student_id', NEW.student_id),
        'update',
        json_object('observation_id', NEW.observation_id, 'student_id', NEW.student_id),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_observation_students_ad
AFTER DELETE ON observation_students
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
    VALUES ('observation_students', json_object('observation_id', OLD.observation_id, 'student_id', OLD.student_id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 1)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'observation_students',
        json_object('observation_id', OLD.observation_id, 'student_id', OLD.student_id),
        'delete',
        NULL,
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

-- Triggers for observation_domains
CREATE TRIGGER IF NOT EXISTS trg_sync_observation_domains_ai
AFTER INSERT ON observation_domains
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
    VALUES ('observation_domains', json_object('domain_id', NEW.domain_id, 'observation_id', NEW.observation_id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'observation_domains',
        json_object('domain_id', NEW.domain_id, 'observation_id', NEW.observation_id),
        'insert',
        json_object('observation_id', NEW.observation_id, 'domain_id', NEW.domain_id),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_observation_domains_au
AFTER UPDATE ON observation_domains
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
    VALUES ('observation_domains', json_object('domain_id', NEW.domain_id, 'observation_id', NEW.observation_id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'observation_domains',
        json_object('domain_id', NEW.domain_id, 'observation_id', NEW.observation_id),
        'update',
        json_object('observation_id', NEW.observation_id, 'domain_id', NEW.domain_id),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_observation_domains_ad
AFTER DELETE ON observation_domains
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
    VALUES ('observation_domains', json_object('domain_id', OLD.domain_id, 'observation_id', OLD.observation_id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 1)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'observation_domains',
        json_object('domain_id', OLD.domain_id, 'observation_id', OLD.observation_id),
        'delete',
        NULL,
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

-- Triggers for unsorted_notes
CREATE TRIGGER IF NOT EXISTS trg_sync_unsorted_notes_ai
AFTER INSERT ON unsorted_notes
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
    VALUES ('unsorted_notes', json_object('id', NEW.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'unsorted_notes',
        json_object('id', NEW.id),
        'insert',
        json_object('id', NEW.id, 'class_id', NEW.class_id, 'raw_text', NEW.raw_text, 'source', NEW.source, 'captured_at', NEW.captured_at, 'created_at', NEW.created_at, 'updated_at', NEW.updated_at),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_unsorted_notes_au
AFTER UPDATE ON unsorted_notes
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
    VALUES ('unsorted_notes', json_object('id', NEW.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'unsorted_notes',
        json_object('id', NEW.id),
        'update',
        json_object('id', NEW.id, 'class_id', NEW.class_id, 'raw_text', NEW.raw_text, 'source', NEW.source, 'captured_at', NEW.captured_at, 'created_at', NEW.created_at, 'updated_at', NEW.updated_at),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_unsorted_notes_ad
AFTER DELETE ON unsorted_notes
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
    VALUES ('unsorted_notes', json_object('id', OLD.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 1)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'unsorted_notes',
        json_object('id', OLD.id),
        'delete',
        NULL,
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

-- Triggers for monthly_reports
CREATE TRIGGER IF NOT EXISTS trg_sync_monthly_reports_ai
AFTER INSERT ON monthly_reports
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
    VALUES ('monthly_reports', json_object('id', NEW.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'monthly_reports',
        json_object('id', NEW.id),
        'insert',
        json_object('id', NEW.id, 'class_id', NEW.class_id, 'student_id', NEW.student_id, 'period_start', NEW.period_start, 'period_end', NEW.period_end, 'period_label', NEW.period_label, 'status', NEW.status, 'draft_text', NEW.draft_text, 'teacher_edited', NEW.teacher_edited, 'created_at', NEW.created_at, 'updated_at', NEW.updated_at),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_monthly_reports_au
AFTER UPDATE ON monthly_reports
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
    VALUES ('monthly_reports', json_object('id', NEW.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'monthly_reports',
        json_object('id', NEW.id),
        'update',
        json_object('id', NEW.id, 'class_id', NEW.class_id, 'student_id', NEW.student_id, 'period_start', NEW.period_start, 'period_end', NEW.period_end, 'period_label', NEW.period_label, 'status', NEW.status, 'draft_text', NEW.draft_text, 'teacher_edited', NEW.teacher_edited, 'created_at', NEW.created_at, 'updated_at', NEW.updated_at),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_monthly_reports_ad
AFTER DELETE ON monthly_reports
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
    VALUES ('monthly_reports', json_object('id', OLD.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 1)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'monthly_reports',
        json_object('id', OLD.id),
        'delete',
        NULL,
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

-- Triggers for report_observations
CREATE TRIGGER IF NOT EXISTS trg_sync_report_observations_ai
AFTER INSERT ON report_observations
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
    VALUES ('report_observations', json_object('observation_id', NEW.observation_id, 'report_id', NEW.report_id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'report_observations',
        json_object('observation_id', NEW.observation_id, 'report_id', NEW.report_id),
        'insert',
        json_object('report_id', NEW.report_id, 'observation_id', NEW.observation_id),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_report_observations_au
AFTER UPDATE ON report_observations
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
    VALUES ('report_observations', json_object('observation_id', NEW.observation_id, 'report_id', NEW.report_id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'report_observations',
        json_object('observation_id', NEW.observation_id, 'report_id', NEW.report_id),
        'update',
        json_object('report_id', NEW.report_id, 'observation_id', NEW.observation_id),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_report_observations_ad
AFTER DELETE ON report_observations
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
    VALUES ('report_observations', json_object('observation_id', OLD.observation_id, 'report_id', OLD.report_id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 1)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'report_observations',
        json_object('observation_id', OLD.observation_id, 'report_id', OLD.report_id),
        'delete',
        NULL,
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

-- Triggers for collation_groups
CREATE TRIGGER IF NOT EXISTS trg_sync_collation_groups_ai
AFTER INSERT ON collation_groups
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
    VALUES ('collation_groups', json_object('id', NEW.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'collation_groups',
        json_object('id', NEW.id),
        'insert',
        json_object('id', NEW.id, 'monthly_report_id', NEW.monthly_report_id, 'student_id', NEW.student_id, 'group_type', NEW.group_type, 'summary_text', NEW.summary_text, 'teacher_edited', NEW.teacher_edited, 'created_at', NEW.created_at, 'updated_at', NEW.updated_at),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_collation_groups_au
AFTER UPDATE ON collation_groups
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
    VALUES ('collation_groups', json_object('id', NEW.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'collation_groups',
        json_object('id', NEW.id),
        'update',
        json_object('id', NEW.id, 'monthly_report_id', NEW.monthly_report_id, 'student_id', NEW.student_id, 'group_type', NEW.group_type, 'summary_text', NEW.summary_text, 'teacher_edited', NEW.teacher_edited, 'created_at', NEW.created_at, 'updated_at', NEW.updated_at),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_collation_groups_ad
AFTER DELETE ON collation_groups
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
    VALUES ('collation_groups', json_object('id', OLD.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 1)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'collation_groups',
        json_object('id', OLD.id),
        'delete',
        NULL,
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

-- Triggers for collation_group_observations
CREATE TRIGGER IF NOT EXISTS trg_sync_collation_group_observations_ai
AFTER INSERT ON collation_group_observations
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
    VALUES ('collation_group_observations', json_object('group_id', NEW.group_id, 'observation_id', NEW.observation_id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'collation_group_observations',
        json_object('group_id', NEW.group_id, 'observation_id', NEW.observation_id),
        'insert',
        json_object('group_id', NEW.group_id, 'observation_id', NEW.observation_id),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_collation_group_observations_au
AFTER UPDATE ON collation_group_observations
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
    VALUES ('collation_group_observations', json_object('group_id', NEW.group_id, 'observation_id', NEW.observation_id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'collation_group_observations',
        json_object('group_id', NEW.group_id, 'observation_id', NEW.observation_id),
        'update',
        json_object('group_id', NEW.group_id, 'observation_id', NEW.observation_id),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_collation_group_observations_ad
AFTER DELETE ON collation_group_observations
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
    VALUES ('collation_group_observations', json_object('group_id', OLD.group_id, 'observation_id', OLD.observation_id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 1)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'collation_group_observations',
        json_object('group_id', OLD.group_id, 'observation_id', OLD.observation_id),
        'delete',
        NULL,
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

-- Triggers for collation_observation_overrides
CREATE TRIGGER IF NOT EXISTS trg_sync_collation_observation_overrides_ai
AFTER INSERT ON collation_observation_overrides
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
    VALUES ('collation_observation_overrides', json_object('monthly_report_id', NEW.monthly_report_id, 'observation_id', NEW.observation_id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'collation_observation_overrides',
        json_object('monthly_report_id', NEW.monthly_report_id, 'observation_id', NEW.observation_id),
        'insert',
        json_object('monthly_report_id', NEW.monthly_report_id, 'observation_id', NEW.observation_id),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_collation_observation_overrides_au
AFTER UPDATE ON collation_observation_overrides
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
    VALUES ('collation_observation_overrides', json_object('monthly_report_id', NEW.monthly_report_id, 'observation_id', NEW.observation_id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'collation_observation_overrides',
        json_object('monthly_report_id', NEW.monthly_report_id, 'observation_id', NEW.observation_id),
        'update',
        json_object('monthly_report_id', NEW.monthly_report_id, 'observation_id', NEW.observation_id),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_collation_observation_overrides_ad
AFTER DELETE ON collation_observation_overrides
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
    VALUES ('collation_observation_overrides', json_object('monthly_report_id', OLD.monthly_report_id, 'observation_id', OLD.observation_id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 1)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'collation_observation_overrides',
        json_object('monthly_report_id', OLD.monthly_report_id, 'observation_id', OLD.observation_id),
        'delete',
        NULL,
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

-- Triggers for photo_activities
CREATE TRIGGER IF NOT EXISTS trg_sync_photo_activities_ai
AFTER INSERT ON photo_activities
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
    VALUES ('photo_activities', json_object('id', NEW.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'photo_activities',
        json_object('id', NEW.id),
        'insert',
        json_object('id', NEW.id, 'class_id', NEW.class_id, 'semester_id', NEW.semester_id, 'name', NEW.name, 'description', NEW.description, 'cover_relative_path', NEW.cover_relative_path, 'cover_sha256', NEW.cover_sha256, 'activity_date', NEW.activity_date, 'category', NEW.category, 'created_at', NEW.created_at, 'updated_at', NEW.updated_at),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_photo_activities_au
AFTER UPDATE ON photo_activities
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
    VALUES ('photo_activities', json_object('id', NEW.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'photo_activities',
        json_object('id', NEW.id),
        'update',
        json_object('id', NEW.id, 'class_id', NEW.class_id, 'semester_id', NEW.semester_id, 'name', NEW.name, 'description', NEW.description, 'cover_relative_path', NEW.cover_relative_path, 'cover_sha256', NEW.cover_sha256, 'activity_date', NEW.activity_date, 'category', NEW.category, 'created_at', NEW.created_at, 'updated_at', NEW.updated_at),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_photo_activities_ad
AFTER DELETE ON photo_activities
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
    VALUES ('photo_activities', json_object('id', OLD.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 1)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'photo_activities',
        json_object('id', OLD.id),
        'delete',
        NULL,
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

-- Triggers for activity_rosters
CREATE TRIGGER IF NOT EXISTS trg_sync_activity_rosters_ai
AFTER INSERT ON activity_rosters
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
    VALUES ('activity_rosters', json_object('activity_id', NEW.activity_id, 'student_id', NEW.student_id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'activity_rosters',
        json_object('activity_id', NEW.activity_id, 'student_id', NEW.student_id),
        'insert',
        json_object('activity_id', NEW.activity_id, 'student_id', NEW.student_id, 'photo_count', NEW.photo_count),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_activity_rosters_au
AFTER UPDATE ON activity_rosters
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
    VALUES ('activity_rosters', json_object('activity_id', NEW.activity_id, 'student_id', NEW.student_id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'activity_rosters',
        json_object('activity_id', NEW.activity_id, 'student_id', NEW.student_id),
        'update',
        json_object('activity_id', NEW.activity_id, 'student_id', NEW.student_id, 'photo_count', NEW.photo_count),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_activity_rosters_ad
AFTER DELETE ON activity_rosters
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
    VALUES ('activity_rosters', json_object('activity_id', OLD.activity_id, 'student_id', OLD.student_id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 1)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'activity_rosters',
        json_object('activity_id', OLD.activity_id, 'student_id', OLD.student_id),
        'delete',
        NULL,
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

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
        json_object('id', NEW.id, 'activity_id', NEW.activity_id, 'relative_path', NEW.relative_path, 'content_sha256', NEW.content_sha256, 'size_bytes', NEW.size_bytes, 'original_filename', NEW.original_filename, 'captured_at', NEW.captured_at, 'created_at', NEW.created_at, 'updated_at', NEW.updated_at),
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
        json_object('id', NEW.id, 'activity_id', NEW.activity_id, 'relative_path', NEW.relative_path, 'content_sha256', NEW.content_sha256, 'size_bytes', NEW.size_bytes, 'original_filename', NEW.original_filename, 'captured_at', NEW.captured_at, 'created_at', NEW.created_at, 'updated_at', NEW.updated_at),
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

-- Triggers for photo_tags
CREATE TRIGGER IF NOT EXISTS trg_sync_photo_tags_ai
AFTER INSERT ON photo_tags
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
    VALUES ('photo_tags', json_object('photo_id', NEW.photo_id, 'student_id', NEW.student_id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'photo_tags',
        json_object('photo_id', NEW.photo_id, 'student_id', NEW.student_id),
        'insert',
        json_object('photo_id', NEW.photo_id, 'student_id', NEW.student_id, 'source', NEW.source, 'face_box_x', NEW.face_box_x, 'face_box_y', NEW.face_box_y, 'face_box_w', NEW.face_box_w, 'face_box_h', NEW.face_box_h, 'created_at', NEW.created_at, 'updated_at', NEW.updated_at),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_photo_tags_au
AFTER UPDATE ON photo_tags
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
    VALUES ('photo_tags', json_object('photo_id', NEW.photo_id, 'student_id', NEW.student_id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'photo_tags',
        json_object('photo_id', NEW.photo_id, 'student_id', NEW.student_id),
        'update',
        json_object('photo_id', NEW.photo_id, 'student_id', NEW.student_id, 'source', NEW.source, 'face_box_x', NEW.face_box_x, 'face_box_y', NEW.face_box_y, 'face_box_w', NEW.face_box_w, 'face_box_h', NEW.face_box_h, 'created_at', NEW.created_at, 'updated_at', NEW.updated_at),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_photo_tags_ad
AFTER DELETE ON photo_tags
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
    VALUES ('photo_tags', json_object('photo_id', OLD.photo_id, 'student_id', OLD.student_id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 1)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'photo_tags',
        json_object('photo_id', OLD.photo_id, 'student_id', OLD.student_id),
        'delete',
        NULL,
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

-- Triggers for face_references
CREATE TRIGGER IF NOT EXISTS trg_sync_face_references_ai
AFTER INSERT ON face_references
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
    VALUES ('face_references', json_object('id', NEW.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'face_references',
        json_object('id', NEW.id),
        'insert',
        json_object('id', NEW.id, 'student_id', NEW.student_id, 'photo_id', NEW.photo_id, 'enrolment_relative_path', NEW.enrolment_relative_path, 'enrolment_sha256', NEW.enrolment_sha256, 'enrolment_size_bytes', NEW.enrolment_size_bytes, 'box_x', NEW.box_x, 'box_y', NEW.box_y, 'box_w', NEW.box_w, 'box_h', NEW.box_h, 'added_at', NEW.added_at),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_face_references_au
AFTER UPDATE ON face_references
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
    VALUES ('face_references', json_object('id', NEW.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'face_references',
        json_object('id', NEW.id),
        'update',
        json_object('id', NEW.id, 'student_id', NEW.student_id, 'photo_id', NEW.photo_id, 'enrolment_relative_path', NEW.enrolment_relative_path, 'enrolment_sha256', NEW.enrolment_sha256, 'enrolment_size_bytes', NEW.enrolment_size_bytes, 'box_x', NEW.box_x, 'box_y', NEW.box_y, 'box_w', NEW.box_w, 'box_h', NEW.box_h, 'added_at', NEW.added_at),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_face_references_ad
AFTER DELETE ON face_references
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
    VALUES ('face_references', json_object('id', OLD.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 1)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'face_references',
        json_object('id', OLD.id),
        'delete',
        NULL,
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

-- Triggers for face_rejections
CREATE TRIGGER IF NOT EXISTS trg_sync_face_rejections_ai
AFTER INSERT ON face_rejections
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
    VALUES ('face_rejections', json_object('id', NEW.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'face_rejections',
        json_object('id', NEW.id),
        'insert',
        json_object('id', NEW.id, 'photo_id', NEW.photo_id, 'student_id', NEW.student_id, 'box_x', NEW.box_x, 'box_y', NEW.box_y, 'box_w', NEW.box_w, 'box_h', NEW.box_h, 'created_at', NEW.created_at),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_face_rejections_au
AFTER UPDATE ON face_rejections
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
    VALUES ('face_rejections', json_object('id', NEW.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'face_rejections',
        json_object('id', NEW.id),
        'update',
        json_object('id', NEW.id, 'photo_id', NEW.photo_id, 'student_id', NEW.student_id, 'box_x', NEW.box_x, 'box_y', NEW.box_y, 'box_w', NEW.box_w, 'box_h', NEW.box_h, 'created_at', NEW.created_at),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_face_rejections_ad
AFTER DELETE ON face_rejections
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
    VALUES ('face_rejections', json_object('id', OLD.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 1)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'face_rejections',
        json_object('id', OLD.id),
        'delete',
        NULL,
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

-- Triggers for face_dismissals
CREATE TRIGGER IF NOT EXISTS trg_sync_face_dismissals_ai
AFTER INSERT ON face_dismissals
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
    VALUES ('face_dismissals', json_object('id', NEW.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'face_dismissals',
        json_object('id', NEW.id),
        'insert',
        json_object('id', NEW.id, 'photo_id', NEW.photo_id, 'box_x', NEW.box_x, 'box_y', NEW.box_y, 'box_w', NEW.box_w, 'box_h', NEW.box_h, 'created_at', NEW.created_at),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_face_dismissals_au
AFTER UPDATE ON face_dismissals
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
    VALUES ('face_dismissals', json_object('id', NEW.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'face_dismissals',
        json_object('id', NEW.id),
        'update',
        json_object('id', NEW.id, 'photo_id', NEW.photo_id, 'box_x', NEW.box_x, 'box_y', NEW.box_y, 'box_w', NEW.box_w, 'box_h', NEW.box_h, 'created_at', NEW.created_at),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_face_dismissals_ad
AFTER DELETE ON face_dismissals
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
    VALUES ('face_dismissals', json_object('id', OLD.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 1)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'face_dismissals',
        json_object('id', OLD.id),
        'delete',
        NULL,
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

-- Triggers for photo_report_selections
CREATE TRIGGER IF NOT EXISTS trg_sync_photo_report_selections_ai
AFTER INSERT ON photo_report_selections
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
    VALUES ('photo_report_selections', json_object('photo_id', NEW.photo_id, 'student_id', NEW.student_id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'photo_report_selections',
        json_object('photo_id', NEW.photo_id, 'student_id', NEW.student_id),
        'insert',
        json_object('student_id', NEW.student_id, 'photo_id', NEW.photo_id, 'created_at', NEW.created_at),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_photo_report_selections_au
AFTER UPDATE ON photo_report_selections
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
    VALUES ('photo_report_selections', json_object('photo_id', NEW.photo_id, 'student_id', NEW.student_id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'photo_report_selections',
        json_object('photo_id', NEW.photo_id, 'student_id', NEW.student_id),
        'update',
        json_object('student_id', NEW.student_id, 'photo_id', NEW.photo_id, 'created_at', NEW.created_at),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_photo_report_selections_ad
AFTER DELETE ON photo_report_selections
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
    VALUES ('photo_report_selections', json_object('photo_id', OLD.photo_id, 'student_id', OLD.student_id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 1)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'photo_report_selections',
        json_object('photo_id', OLD.photo_id, 'student_id', OLD.student_id),
        'delete',
        NULL,
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

-- Triggers for photo_report_done
CREATE TRIGGER IF NOT EXISTS trg_sync_photo_report_done_ai
AFTER INSERT ON photo_report_done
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
    VALUES ('photo_report_done', json_object('semester_id', NEW.semester_id, 'student_id', NEW.student_id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'photo_report_done',
        json_object('semester_id', NEW.semester_id, 'student_id', NEW.student_id),
        'insert',
        json_object('student_id', NEW.student_id, 'semester_id', NEW.semester_id, 'signed_off_at', NEW.signed_off_at),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_photo_report_done_au
AFTER UPDATE ON photo_report_done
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
    VALUES ('photo_report_done', json_object('semester_id', NEW.semester_id, 'student_id', NEW.student_id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'photo_report_done',
        json_object('semester_id', NEW.semester_id, 'student_id', NEW.student_id),
        'update',
        json_object('student_id', NEW.student_id, 'semester_id', NEW.semester_id, 'signed_off_at', NEW.signed_off_at),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_photo_report_done_ad
AFTER DELETE ON photo_report_done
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
    VALUES ('photo_report_done', json_object('semester_id', OLD.semester_id, 'student_id', OLD.student_id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 1)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'photo_report_done',
        json_object('semester_id', OLD.semester_id, 'student_id', OLD.student_id),
        'delete',
        NULL,
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

-- Triggers for photo_report_notices
CREATE TRIGGER IF NOT EXISTS trg_sync_photo_report_notices_ai
AFTER INSERT ON photo_report_notices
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
    VALUES ('photo_report_notices', json_object('id', NEW.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'photo_report_notices',
        json_object('id', NEW.id),
        'insert',
        json_object('id', NEW.id, 'message', NEW.message, 'created_at', NEW.created_at),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_photo_report_notices_au
AFTER UPDATE ON photo_report_notices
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
    VALUES ('photo_report_notices', json_object('id', NEW.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 0)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'photo_report_notices',
        json_object('id', NEW.id),
        'update',
        json_object('id', NEW.id, 'message', NEW.message, 'created_at', NEW.created_at),
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;

CREATE TRIGGER IF NOT EXISTS trg_sync_photo_report_notices_ad
AFTER DELETE ON photo_report_notices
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
    VALUES ('photo_report_notices', json_object('id', OLD.id), (SELECT last_hlc FROM sync_meta WHERE id = 1), 1)
    ON CONFLICT(table_name, pk_json) DO UPDATE SET
        hlc = excluded.hlc,
        deleted = excluded.deleted;
    INSERT INTO sync_outbox (table_name, pk_json, op, row_json, hlc)
    VALUES (
        'photo_report_notices',
        json_object('id', OLD.id),
        'delete',
        NULL,
        (SELECT last_hlc FROM sync_meta WHERE id = 1)
    );
END;
