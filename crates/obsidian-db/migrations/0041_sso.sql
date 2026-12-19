CREATE TABLE user_sso_identities (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id      INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    issuer       TEXT    NOT NULL,
    subject      TEXT    NOT NULL,
    email        TEXT    DEFAULT NULL,
    created_at   INTEGER NOT NULL DEFAULT (unixepoch()),
    last_used_at INTEGER DEFAULT NULL
);
CREATE UNIQUE INDEX idx_user_sso_identities_subject ON user_sso_identities (issuer, subject);
CREATE UNIQUE INDEX idx_user_sso_identities_user ON user_sso_identities (user_id, issuer);
