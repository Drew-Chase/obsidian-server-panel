CREATE TABLE database_hosts
(
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    name          TEXT    NOT NULL UNIQUE,
    host          TEXT    NOT NULL,
    port          INTEGER NOT NULL DEFAULT 3306,
    username      TEXT    NOT NULL,
    password      TEXT    NOT NULL, -- sealed with the panel's secret key
    public_host   TEXT    DEFAULT NULL, -- address shown to users; NULL = host
    max_databases INTEGER DEFAULT NULL,
    managed       INTEGER NOT NULL DEFAULT 0, -- 1 while OBSIDIAN_DATABASE_HOST provides it
    created_at    INTEGER NOT NULL DEFAULT (unixepoch())
);

CREATE TABLE instance_databases
(
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    instance_id INTEGER NOT NULL REFERENCES instances (id) ON DELETE CASCADE,
    host_id     INTEGER NOT NULL REFERENCES database_hosts (id) ON DELETE RESTRICT,
    name        TEXT    NOT NULL,
    username    TEXT    NOT NULL,
    password    TEXT    NOT NULL, -- sealed with the panel's secret key
    remote      TEXT    NOT NULL DEFAULT '%',
    created_at  INTEGER NOT NULL DEFAULT (unixepoch()),
    UNIQUE (host_id, name),
    UNIQUE (host_id, username)
);
CREATE INDEX idx_instance_databases_instance ON instance_databases (instance_id);

CREATE TABLE instance_database_limits
(
    instance_id   INTEGER PRIMARY KEY REFERENCES instances (id) ON DELETE CASCADE,
    max_databases INTEGER NOT NULL
);

-- databases.manage (1 << 23) joins the admin and co-owner presets.
UPDATE instance_members SET permissions = permissions | 8388608 WHERE role IN ('admin', 'co_owner');
