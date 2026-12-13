-- 0008_school_calendar.sql
-- Adds lightweight School Calendar Events and non-prep Todos tables (ADR-0013).

CREATE TABLE IF NOT EXISTS calendar_events (
    id TEXT PRIMARY KEY,
    title TEXT NOT NULL,
    start_date TEXT NOT NULL,
    end_date TEXT NOT NULL,
    start_time TEXT,
    end_time TEXT,
    color TEXT NOT NULL,
    notes TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    CHECK (length(trim(title)) > 0),
    CHECK (end_date >= start_date),
    CHECK (end_time IS NULL OR (start_time IS NOT NULL AND end_time >= start_time))
);

CREATE INDEX IF NOT EXISTS idx_calendar_events_date_range
    ON calendar_events (start_date, end_date);

CREATE TABLE IF NOT EXISTS calendar_todos (
    id TEXT PRIMARY KEY,
    title TEXT NOT NULL,
    notes TEXT,
    due_date TEXT,
    event_id TEXT REFERENCES calendar_events(id) ON DELETE SET NULL,
    completed_at TEXT,
    sort_order INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    CHECK (length(trim(title)) > 0)
);

CREATE INDEX IF NOT EXISTS idx_calendar_todos_order
    ON calendar_todos (completed_at, due_date, sort_order);

CREATE INDEX IF NOT EXISTS idx_calendar_todos_event_id
    ON calendar_todos (event_id);
