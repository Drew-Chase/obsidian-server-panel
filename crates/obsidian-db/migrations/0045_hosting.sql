-- Server slugs: the DNS label in {server}.{account}.{domain}. Rows from before this migration are given one from
-- their name when the database opens (obsidian-db/src/slugs.rs), because SQLite cannot slugify.
ALTER TABLE instances ADD COLUMN slug TEXT DEFAULT NULL;
CREATE UNIQUE INDEX IF NOT EXISTS idx_instances_slug ON instances (slug);

-- A renamed server keeps answering at its old slug for 7 days.
CREATE TABLE IF NOT EXISTS instance_slug_aliases
(
    slug        TEXT PRIMARY KEY,
    instance_id INTEGER NOT NULL REFERENCES instances (id) ON DELETE CASCADE,
    expires_at  INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_instance_slug_aliases_instance ON instance_slug_aliases (instance_id);

-- Resource limits an administrator sets. NULL means no limit beyond the panel's own.
ALTER TABLE instances ADD COLUMN memory_limit_mb INTEGER DEFAULT NULL CHECK (memory_limit_mb > 0);
ALTER TABLE instances ADD COLUMN disk_limit_gb INTEGER DEFAULT NULL CHECK (disk_limit_gb > 0);
ALTER TABLE users ADD COLUMN memory_limit_mb INTEGER DEFAULT NULL CHECK (memory_limit_mb > 0);
ALTER TABLE users ADD COLUMN disk_limit_gb INTEGER DEFAULT NULL CHECK (disk_limit_gb > 0);
