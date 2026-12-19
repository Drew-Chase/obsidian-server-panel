CREATE TABLE IF NOT EXISTS temporary_bans
(
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    instance_id INTEGER NOT NULL REFERENCES instances (id) ON DELETE CASCADE,
    kind        TEXT    NOT NULL CHECK (kind IN ('player', 'ip')),
    target      TEXT    NOT NULL,
    expires_at  INTEGER NOT NULL
);
CREATE UNIQUE INDEX IF NOT EXISTS idx_temporary_bans_target ON temporary_bans (instance_id, kind, target);
CREATE INDEX IF NOT EXISTS idx_temporary_bans_expiry ON temporary_bans (expires_at);
