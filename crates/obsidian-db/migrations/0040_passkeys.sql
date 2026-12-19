ALTER TABLE users ADD COLUMN passkey_handle TEXT DEFAULT NULL;
CREATE UNIQUE INDEX idx_users_passkey_handle ON users (passkey_handle);

CREATE TABLE user_passkeys (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id       INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    credential_id TEXT    NOT NULL UNIQUE,
    name          TEXT    NOT NULL,
    rp_id         TEXT    NOT NULL,
    passkey       TEXT    NOT NULL,
    created_at    INTEGER NOT NULL DEFAULT (unixepoch()),
    last_used_at  INTEGER DEFAULT NULL
);
CREATE INDEX idx_user_passkeys_user ON user_passkeys (user_id);
