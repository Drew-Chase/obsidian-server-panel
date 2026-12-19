ALTER TABLE mods ADD COLUMN pinned INTEGER NOT NULL DEFAULT 0;
ALTER TABLE mods ADD COLUMN previous_filename TEXT;
ALTER TABLE mods ADD COLUMN previous_version_id TEXT;
ALTER TABLE mods ADD COLUMN staged_filename TEXT;
ALTER TABLE mods ADD COLUMN staged_version_id TEXT;
ALTER TABLE mods ADD COLUMN staged_revert INTEGER NOT NULL DEFAULT 0;

CREATE TABLE instance_content_settings
(
    instance_id INTEGER PRIMARY KEY REFERENCES instances (id) ON DELETE CASCADE,
    channel     TEXT NOT NULL DEFAULT 'release'
);
