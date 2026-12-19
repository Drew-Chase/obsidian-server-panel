CREATE TABLE accounts
(
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    slug            TEXT    NOT NULL UNIQUE,
    tier            TEXT    NOT NULL,
    state           TEXT    NOT NULL DEFAULT 'active' CHECK (state IN ('active', 'suspended')),
    container_ip    TEXT    NOT NULL UNIQUE,
    disk_used_bytes INTEGER DEFAULT NULL,
    disk_checked_at INTEGER DEFAULT NULL,
    created_at      INTEGER NOT NULL,
    updated_at      INTEGER NOT NULL
);

-- Names freed by a rename or a deletion stay blocked until expires_at. A rename's hold keeps the
-- account's id, so that account alone may take its old name back. A deletion that kept the data
-- volume records it, so a repeated delete can still remove it.
CREATE TABLE slug_holds
(
    slug       TEXT PRIMARY KEY,
    account_id INTEGER DEFAULT NULL REFERENCES accounts (id) ON DELETE SET NULL,
    volume     TEXT    DEFAULT NULL,
    expires_at INTEGER NOT NULL
);

CREATE TABLE published_ports
(
    port       INTEGER PRIMARY KEY,
    account_id INTEGER NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    purpose    TEXT    NOT NULL CHECK (purpose IN ('sftp', 'extra')),
    protocol   TEXT    NOT NULL DEFAULT 'both' CHECK (protocol IN ('tcp', 'udp', 'both'))
);
CREATE INDEX idx_published_ports_account ON published_ports (account_id);

CREATE TABLE routes
(
    account_id INTEGER PRIMARY KEY REFERENCES accounts (id) ON DELETE CASCADE,
    route_set  TEXT    NOT NULL,
    updated_at INTEGER NOT NULL
);

-- SHA-256 of each panel token. A container gets a new token whenever it is created.
CREATE TABLE tokens
(
    hash       TEXT PRIMARY KEY,
    account_id INTEGER NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    created_at INTEGER NOT NULL
);
CREATE INDEX idx_tokens_account ON tokens (account_id);
