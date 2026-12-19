CREATE TABLE activity_log (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    instance_id   INTEGER DEFAULT NULL REFERENCES instances (id) ON DELETE SET NULL,
    instance_name TEXT    DEFAULT NULL,
    user_id       INTEGER DEFAULT NULL REFERENCES users (id) ON DELETE SET NULL,
    username      TEXT    DEFAULT NULL,
    source        TEXT    NOT NULL,
    ip            TEXT    DEFAULT NULL,
    action        TEXT    NOT NULL,
    target        TEXT    DEFAULT NULL,
    details       TEXT    DEFAULT NULL,
    created_at    INTEGER NOT NULL DEFAULT (unixepoch())
);
CREATE INDEX idx_activity_instance ON activity_log (instance_id, id);
CREATE INDEX idx_activity_user ON activity_log (user_id, id);
CREATE INDEX idx_activity_created ON activity_log (created_at);

UPDATE instance_members SET permissions = permissions | 4194304 WHERE role IN ('moderator', 'admin', 'co_owner');
