-- Off-site copies of backups. The bucket is the source of truth; these rows only index it. Rows outlive their server,
-- so discarding a deleted server's backups can still find the copies to remove.
CREATE TABLE IF NOT EXISTS offsite_snapshots
(
    folder      TEXT    NOT NULL,
    id          TEXT    NOT NULL,
    instance_id INTEGER NOT NULL,
    label       TEXT    NOT NULL,
    file_count  INTEGER NOT NULL,
    size_bytes  INTEGER NOT NULL,
    created_at  INTEGER NOT NULL,
    uploaded_at INTEGER NOT NULL DEFAULT (unixepoch()),
    PRIMARY KEY (folder, id)
);
CREATE INDEX IF NOT EXISTS idx_offsite_snapshots_instance ON offsite_snapshots (instance_id);
