-- 0006_print_profiles.sql
-- Adds Vault-stored Print Profiles and live per-Asset print profile links / field overrides.

CREATE TABLE IF NOT EXISTS print_profiles (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    paper_size TEXT NOT NULL CHECK (paper_size IN ('a4', 'a3')),
    paper_source TEXT NOT NULL CHECK (paper_source IN ('auto', 'bypassTray')),
    copies INTEGER NOT NULL CHECK (copies >= 1 AND copies <= 999),
    color_mode TEXT NOT NULL CHECK (color_mode IN ('grayscale', 'color')),
    duplex_mode TEXT NOT NULL CHECK (duplex_mode IN ('oneSided', 'twoSidedLongEdge', 'twoSidedShortEdge')),
    scaling_mode TEXT NOT NULL CHECK (scaling_mode IN ('fitToPage', 'actualSize')),
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE UNIQUE INDEX IF NOT EXISTS idx_print_profiles_name_nocase
    ON print_profiles (LOWER(name));

ALTER TABLE assets
    ADD COLUMN print_profile_id TEXT REFERENCES print_profiles(id) ON DELETE SET NULL;

ALTER TABLE assets
    ADD COLUMN print_overrides_json TEXT;

CREATE INDEX IF NOT EXISTS idx_assets_print_profile_id
    ON assets (print_profile_id);
