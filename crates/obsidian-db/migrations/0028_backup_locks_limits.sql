ALTER TABLE backup_snapshots ADD COLUMN locked INTEGER NOT NULL DEFAULT 0;

CREATE TABLE IF NOT EXISTS backup_limits
(
    instance_id INTEGER PRIMARY KEY REFERENCES instances (id) ON DELETE CASCADE,
    max_count   INTEGER DEFAULT NULL CHECK (max_count >= 0),
    max_bytes   INTEGER DEFAULT NULL CHECK (max_bytes >= 0)
);

CREATE TABLE IF NOT EXISTS user_backup_limits
(
    user_id   INTEGER PRIMARY KEY REFERENCES users (id) ON DELETE CASCADE,
    max_count INTEGER DEFAULT NULL CHECK (max_count >= 0),
    max_bytes INTEGER DEFAULT NULL CHECK (max_bytes >= 0)
);
