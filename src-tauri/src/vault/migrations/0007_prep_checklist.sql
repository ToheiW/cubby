-- 0007_prep_checklist.sql
-- Adds reusable Asset Prep Step configuration, explicit Already Made flag,
-- and per-(Timetable Week, Asset) Prep Checklist completion/override tracking (ADR-0012).

ALTER TABLE assets
    ADD COLUMN prep_steps_json TEXT;

ALTER TABLE assets
    ADD COLUMN prep_no_prep_needed INTEGER NOT NULL DEFAULT 0 CHECK (prep_no_prep_needed IN (0, 1));

ALTER TABLE assets
    ADD COLUMN already_made INTEGER NOT NULL DEFAULT 0 CHECK (already_made IN (0, 1));

CREATE TABLE IF NOT EXISTS timetable_week_asset_prep (
    week_start_date TEXT NOT NULL REFERENCES timetable_weeks(week_start_date) ON DELETE CASCADE,
    asset_id TEXT NOT NULL REFERENCES assets(id) ON DELETE CASCADE,
    completed_steps_json TEXT NOT NULL DEFAULT '[]',
    extra_steps_json TEXT NOT NULL DEFAULT '[]',
    removed_steps_json TEXT NOT NULL DEFAULT '[]',
    updated_at TEXT NOT NULL,
    PRIMARY KEY (week_start_date, asset_id)
);

CREATE INDEX IF NOT EXISTS idx_timetable_week_asset_prep_asset
    ON timetable_week_asset_prep (asset_id);
