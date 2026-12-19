CREATE TABLE IF NOT EXISTS instance_ports
(
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    instance_id INTEGER NOT NULL REFERENCES instances (id) ON DELETE CASCADE,
    name        TEXT    NOT NULL,
    port        INTEGER NOT NULL CHECK (port BETWEEN 1 AND 65535),
    protocol    TEXT    NOT NULL CHECK (protocol IN ('tcp', 'udp')),
    upnp        INTEGER NOT NULL DEFAULT 0,
    created_at  INTEGER NOT NULL DEFAULT (unixepoch())
);
CREATE UNIQUE INDEX IF NOT EXISTS idx_instance_ports_name ON instance_ports (instance_id, name COLLATE NOCASE);
