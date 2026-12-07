ALTER TABLE instances ADD COLUMN rcon_enabled INTEGER NOT NULL DEFAULT 1;
ALTER TABLE instances ADD COLUMN rcon_port INTEGER;
CREATE UNIQUE INDEX IF NOT EXISTS idx_instances_rcon_port ON instances (rcon_port) WHERE rcon_port IS NOT NULL;
