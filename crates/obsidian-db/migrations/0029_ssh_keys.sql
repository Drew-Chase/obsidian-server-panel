CREATE TABLE ssh_keys (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id      INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    name         TEXT    NOT NULL,
    public_key   TEXT    NOT NULL,
    algorithm    TEXT    NOT NULL,
    fingerprint  TEXT    NOT NULL,
    created_at   INTEGER NOT NULL DEFAULT (unixepoch()),
    last_used_at INTEGER DEFAULT NULL,
    UNIQUE (user_id, fingerprint)
);
CREATE INDEX idx_ssh_keys_fingerprint ON ssh_keys (fingerprint);
