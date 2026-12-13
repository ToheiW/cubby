-- Migration 0005: Weekly Timetable & Schedule Template (ADR-0002, ADR-0009)
-- Additive migration creating the singleton Schedule Template tables and lazily
-- materialized per-week Timetable snapshot tables inside the self-contained Vault database.

CREATE TABLE IF NOT EXISTS schedule_template_config (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    active_weekdays TEXT NOT NULL DEFAULT '[1,2,3,4,5]',
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS schedule_template_rows (
    id TEXT PRIMARY KEY,
    start_time TEXT NOT NULL,
    end_time TEXT,
    default_label TEXT,
    sort_order INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS schedule_template_slots (
    template_row_id TEXT NOT NULL REFERENCES schedule_template_rows(id) ON DELETE CASCADE,
    weekday INTEGER NOT NULL CHECK (weekday BETWEEN 1 AND 7),
    label_override TEXT,
    no_plan_needed INTEGER NOT NULL DEFAULT 0 CHECK (no_plan_needed IN (0, 1)),
    PRIMARY KEY (template_row_id, weekday)
);

CREATE TABLE IF NOT EXISTS timetable_weeks (
    week_start_date TEXT PRIMARY KEY,
    note TEXT,
    template_fingerprint TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS timetable_week_days (
    week_start_date TEXT NOT NULL REFERENCES timetable_weeks(week_start_date) ON DELETE CASCADE,
    weekday INTEGER NOT NULL CHECK (weekday BETWEEN 1 AND 7),
    is_extra_day INTEGER NOT NULL DEFAULT 0 CHECK (is_extra_day IN (0, 1)),
    is_day_off INTEGER NOT NULL DEFAULT 0 CHECK (is_day_off IN (0, 1)),
    day_off_reason TEXT,
    PRIMARY KEY (week_start_date, weekday)
);

CREATE TABLE IF NOT EXISTS timetable_week_rows (
    id TEXT PRIMARY KEY,
    week_start_date TEXT NOT NULL REFERENCES timetable_weeks(week_start_date) ON DELETE CASCADE,
    source_template_row_id TEXT,
    start_time TEXT NOT NULL,
    end_time TEXT,
    default_label TEXT,
    sort_order INTEGER NOT NULL DEFAULT 0,
    is_hidden INTEGER NOT NULL DEFAULT 0 CHECK (is_hidden IN (0, 1)),
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS timetable_week_slots (
    week_row_id TEXT NOT NULL REFERENCES timetable_week_rows(id) ON DELETE CASCADE,
    weekday INTEGER NOT NULL CHECK (weekday BETWEEN 1 AND 7),
    base_label TEXT,
    label_override TEXT,
    time_override TEXT,
    base_no_plan_needed INTEGER NOT NULL DEFAULT 0 CHECK (base_no_plan_needed IN (0, 1)),
    no_plan_needed_override INTEGER CHECK (no_plan_needed_override IN (0, 1)),
    freeform_note TEXT,
    PRIMARY KEY (week_row_id, weekday)
);

CREATE TABLE IF NOT EXISTS timetable_slot_items (
    id TEXT PRIMARY KEY,
    week_start_date TEXT NOT NULL REFERENCES timetable_weeks(week_start_date) ON DELETE CASCADE,
    week_row_id TEXT NOT NULL REFERENCES timetable_week_rows(id) ON DELETE CASCADE,
    weekday INTEGER NOT NULL CHECK (weekday BETWEEN 1 AND 7),
    item_kind TEXT NOT NULL CHECK (item_kind IN ('lesson', 'asset', 'asset_group')),
    lesson_id TEXT REFERENCES lessons(id) ON DELETE CASCADE,
    asset_id TEXT REFERENCES assets(id) ON DELETE CASCADE,
    asset_group_id TEXT REFERENCES asset_groups(id) ON DELETE CASCADE,
    sort_order INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL,
    CHECK (
        (item_kind = 'lesson' AND lesson_id IS NOT NULL AND asset_id IS NULL AND asset_group_id IS NULL)
        OR (item_kind = 'asset' AND asset_id IS NOT NULL AND lesson_id IS NULL AND asset_group_id IS NULL)
        OR (item_kind = 'asset_group' AND asset_group_id IS NOT NULL AND lesson_id IS NULL AND asset_id IS NULL)
    )
);

CREATE TABLE IF NOT EXISTS timetable_unscheduled_items (
    id TEXT PRIMARY KEY,
    week_start_date TEXT NOT NULL REFERENCES timetable_weeks(week_start_date) ON DELETE CASCADE,
    item_kind TEXT NOT NULL CHECK (item_kind IN ('lesson', 'asset', 'asset_group')),
    lesson_id TEXT REFERENCES lessons(id) ON DELETE CASCADE,
    asset_id TEXT REFERENCES assets(id) ON DELETE CASCADE,
    asset_group_id TEXT REFERENCES asset_groups(id) ON DELETE CASCADE,
    sort_order INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL,
    CHECK (
        (item_kind = 'lesson' AND lesson_id IS NOT NULL AND asset_id IS NULL AND asset_group_id IS NULL)
        OR (item_kind = 'asset' AND asset_id IS NOT NULL AND lesson_id IS NULL AND asset_group_id IS NULL)
        OR (item_kind = 'asset_group' AND asset_group_id IS NOT NULL AND lesson_id IS NULL AND asset_id IS NULL)
    )
);

CREATE INDEX IF NOT EXISTS idx_schedule_template_rows_sort ON schedule_template_rows(sort_order, created_at);
CREATE INDEX IF NOT EXISTS idx_timetable_week_rows_week ON timetable_week_rows(week_start_date, sort_order, created_at);
CREATE INDEX IF NOT EXISTS idx_timetable_slot_items_slot ON timetable_slot_items(week_start_date, week_row_id, weekday, sort_order, created_at);
CREATE INDEX IF NOT EXISTS idx_timetable_slot_items_lesson ON timetable_slot_items(lesson_id);
CREATE INDEX IF NOT EXISTS idx_timetable_slot_items_asset ON timetable_slot_items(asset_id);
CREATE INDEX IF NOT EXISTS idx_timetable_slot_items_group ON timetable_slot_items(asset_group_id);
CREATE INDEX IF NOT EXISTS idx_timetable_unscheduled_items_week ON timetable_unscheduled_items(week_start_date, sort_order, created_at);
CREATE INDEX IF NOT EXISTS idx_timetable_unscheduled_items_lesson ON timetable_unscheduled_items(lesson_id);
CREATE INDEX IF NOT EXISTS idx_timetable_unscheduled_items_asset ON timetable_unscheduled_items(asset_id);
CREATE INDEX IF NOT EXISTS idx_timetable_unscheduled_items_group ON timetable_unscheduled_items(asset_group_id);
