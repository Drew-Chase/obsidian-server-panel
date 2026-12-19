ALTER TABLE users ADD COLUMN email_verified_at INTEGER DEFAULT NULL;

CREATE TABLE email_verifications (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id    INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    email      TEXT    NOT NULL,
    code_hash  TEXT    NOT NULL,
    failures   INTEGER NOT NULL DEFAULT 0,
    created_at INTEGER NOT NULL DEFAULT (unixepoch()),
    expires_at INTEGER NOT NULL,
    used_at    INTEGER DEFAULT NULL
);
CREATE INDEX idx_email_verifications_user ON email_verifications (user_id);

-- Duplicates found while adding the unique indexes, with what was changed, so the panel can report them.
CREATE TABLE account_conflicts (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id     INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    kept_by     INTEGER DEFAULT NULL REFERENCES users (id) ON DELETE SET NULL,
    field       TEXT    NOT NULL,
    previous    TEXT    NOT NULL,
    replacement TEXT    DEFAULT NULL,
    created_at  INTEGER NOT NULL DEFAULT (unixepoch()),
    reported_at INTEGER DEFAULT NULL
);

UPDATE users SET email = NULLIF(trim(email), '') WHERE email IS NOT NULL;

-- An emailed sign-in code that was entered proves the address belongs to the account.
UPDATE users
SET email_verified_at = (
    SELECT max(e.created_at) FROM security_events e
    WHERE e.user_id = users.id AND e.kind = 'new_ip_login' AND e.details = 'email'
)
WHERE email IS NOT NULL;

WITH ranked AS (
    SELECT id, username,
           row_number() OVER owners AS position,
           first_value(id) OVER owners AS keeper
    FROM users
    WINDOW owners AS (PARTITION BY username COLLATE NOCASE ORDER BY id)
)
INSERT INTO account_conflicts (user_id, kept_by, field, previous, replacement)
SELECT id, keeper, 'username', username, username || '-' || id FROM ranked WHERE position > 1;

UPDATE account_conflicts
SET replacement = 'user-' || user_id || '-' || lower(hex(randomblob(4)))
WHERE field = 'username'
  AND EXISTS (SELECT 1 FROM users u WHERE u.username = account_conflicts.replacement COLLATE NOCASE);

UPDATE users
SET username = (SELECT c.replacement FROM account_conflicts c WHERE c.user_id = users.id AND c.field = 'username')
WHERE id IN (SELECT user_id FROM account_conflicts WHERE field = 'username');

-- A confirmed address wins over unconfirmed copies of it, then the oldest account.
WITH ranked AS (
    SELECT id, email,
           row_number() OVER holders AS position,
           first_value(id) OVER holders AS keeper
    FROM users
    WHERE email IS NOT NULL
    WINDOW holders AS (PARTITION BY email COLLATE NOCASE ORDER BY email_verified_at IS NULL, id)
)
INSERT INTO account_conflicts (user_id, kept_by, field, previous)
SELECT id, keeper, 'email', email FROM ranked WHERE position > 1;

UPDATE users
SET email = NULL, email_verified_at = NULL
WHERE id IN (SELECT user_id FROM account_conflicts WHERE field = 'email');

CREATE UNIQUE INDEX idx_users_username_nocase ON users (username COLLATE NOCASE);
CREATE UNIQUE INDEX idx_users_email_nocase ON users (email COLLATE NOCASE);

INSERT INTO notifications (user_id, kind, title, body)
SELECT id, 'security', 'Confirm your email address',
       'Password reset links are now sent only to confirmed addresses. Confirm ' || email ||
       ' under Settings, Account, Email address.'
FROM users
WHERE email IS NOT NULL AND email_verified_at IS NULL;
