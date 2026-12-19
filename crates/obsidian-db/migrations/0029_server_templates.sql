CREATE TABLE server_templates
(
    id             INTEGER PRIMARY KEY AUTOINCREMENT,
    name           TEXT    NOT NULL,
    description    TEXT    NOT NULL DEFAULT '',
    created_by     INTEGER DEFAULT NULL REFERENCES users (id) ON DELETE SET NULL,
    shared         INTEGER NOT NULL DEFAULT 0,
    snapshot_id    TEXT    NOT NULL UNIQUE,
    source_name    TEXT    NOT NULL DEFAULT '',
    loader         TEXT    NOT NULL,
    mc_version     TEXT    NOT NULL,
    loader_version TEXT    DEFAULT NULL,
    jvm_args       TEXT    NOT NULL DEFAULT '',
    minecraft_args TEXT    NOT NULL DEFAULT '--nogui',
    memory_min     INTEGER NOT NULL DEFAULT 1024,
    memory_max     INTEGER NOT NULL DEFAULT 2048,
    imported       INTEGER NOT NULL DEFAULT 0,
    includes_world INTEGER NOT NULL DEFAULT 0,
    file_count     INTEGER NOT NULL DEFAULT 0,
    size_bytes     INTEGER NOT NULL DEFAULT 0,
    created_at     INTEGER NOT NULL DEFAULT (unixepoch())
);
CREATE INDEX idx_server_templates_creator ON server_templates (created_by);

CREATE TABLE server_template_content
(
    template_id      INTEGER NOT NULL REFERENCES server_templates (id) ON DELETE CASCADE,
    filename         TEXT    NOT NULL,
    name             TEXT    DEFAULT NULL,
    project_id       TEXT    DEFAULT NULL,
    version_id       TEXT    DEFAULT NULL,
    icon             BLOB    DEFAULT NULL,
    platform         INTEGER DEFAULT NULL,
    kind             INTEGER NOT NULL DEFAULT 0,
    mod_id           TEXT    DEFAULT NULL,
    depends          TEXT    NOT NULL DEFAULT '[]',
    minecraft_range  TEXT    DEFAULT NULL,
    metadata_version INTEGER NOT NULL DEFAULT 0,
    match_attempted  INTEGER NOT NULL DEFAULT 0,
    pinned           INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (template_id, filename)
);
