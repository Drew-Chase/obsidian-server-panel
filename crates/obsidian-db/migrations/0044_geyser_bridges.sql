CREATE TABLE IF NOT EXISTS geyser_bridges
(
    instance_id INTEGER PRIMARY KEY REFERENCES instances (id) ON DELETE CASCADE,
    port_id     INTEGER NOT NULL REFERENCES instance_ports (id) ON DELETE CASCADE,
    created_at  INTEGER NOT NULL DEFAULT (unixepoch())
);
