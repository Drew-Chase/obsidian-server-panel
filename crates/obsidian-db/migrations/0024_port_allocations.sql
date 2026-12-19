CREATE TABLE IF NOT EXISTS port_allocations
(
    port        INTEGER NOT NULL CHECK (port BETWEEN 1 AND 65535),
    protocol    TEXT    NOT NULL CHECK (protocol IN ('tcp', 'udp')),
    instance_id INTEGER REFERENCES instances (id) ON DELETE CASCADE,
    purpose     TEXT    NOT NULL, -- game, rcon, map:<kind>, panel or sftp
    PRIMARY KEY (port, protocol)
);
CREATE UNIQUE INDEX IF NOT EXISTS idx_port_allocations_owner ON port_allocations (COALESCE(instance_id, 0), purpose, protocol);

INSERT OR IGNORE INTO port_allocations (port, protocol, instance_id, purpose)
SELECT port, 'tcp', id, 'game' FROM instances WHERE port BETWEEN 1 AND 65535 ORDER BY id;

INSERT OR IGNORE INTO port_allocations (port, protocol, instance_id, purpose)
SELECT rcon_port, 'tcp', id, 'rcon' FROM instances WHERE rcon_port BETWEEN 1 AND 65535 ORDER BY id;
