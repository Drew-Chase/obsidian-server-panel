-- The id a billing system knows the account by, so provisioning calls can be repeated safely.
ALTER TABLE users ADD COLUMN external_id TEXT DEFAULT NULL;
CREATE UNIQUE INDEX idx_users_external_id ON users (external_id) WHERE external_id IS NOT NULL;

ALTER TABLE users ADD COLUMN suspended_at INTEGER DEFAULT NULL;
ALTER TABLE users ADD COLUMN suspension_reason TEXT DEFAULT NULL;

ALTER TABLE instances ADD COLUMN suspended_at INTEGER DEFAULT NULL;
ALTER TABLE instances ADD COLUMN suspension_reason TEXT DEFAULT NULL;

CREATE TABLE service_tokens (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    name         TEXT    NOT NULL,
    token_hash   TEXT    NOT NULL UNIQUE,
    created_by   INTEGER DEFAULT NULL REFERENCES users (id) ON DELETE SET NULL,
    created_at   INTEGER NOT NULL DEFAULT (unixepoch()),
    last_used_at INTEGER DEFAULT NULL
);
