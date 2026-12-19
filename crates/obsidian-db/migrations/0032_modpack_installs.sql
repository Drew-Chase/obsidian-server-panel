CREATE TABLE IF NOT EXISTS modpack_installs
(
    instance_id INTEGER PRIMARY KEY REFERENCES instances (id) ON DELETE CASCADE,
    owner_id    INTEGER NOT NULL,
    platform    INTEGER NOT NULL,
    project_id  TEXT    NOT NULL,
    version_id  TEXT    NOT NULL,
    running     INTEGER NOT NULL DEFAULT 1,
    error       TEXT    DEFAULT NULL,
    progress    TEXT    NOT NULL, -- JSON: the next step and the files still missing
    created_at  INTEGER NOT NULL DEFAULT (unixepoch()),
    updated_at  INTEGER NOT NULL DEFAULT (unixepoch())
);
