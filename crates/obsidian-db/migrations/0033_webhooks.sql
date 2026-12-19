CREATE TABLE webhooks (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    instance_id   INTEGER NOT NULL REFERENCES instances (id) ON DELETE CASCADE,
    name          TEXT    NOT NULL,
    format        TEXT    NOT NULL,
    url_sealed    TEXT    NOT NULL, -- encrypted with the panel's secret key
    url_hint      TEXT    NOT NULL,
    events        TEXT    NOT NULL DEFAULT '[]',
    templates     TEXT    NOT NULL DEFAULT '{}',
    enabled       INTEGER NOT NULL DEFAULT 1,
    allow_private INTEGER NOT NULL DEFAULT 0, -- set only when an administrator saved the address
    created_by    INTEGER DEFAULT NULL REFERENCES users (id) ON DELETE SET NULL,
    created_at    INTEGER NOT NULL DEFAULT (unixepoch()),
    updated_at    INTEGER NOT NULL DEFAULT (unixepoch())
);
CREATE INDEX idx_webhooks_instance ON webhooks (instance_id);

CREATE TABLE webhook_deliveries (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    webhook_id  INTEGER NOT NULL REFERENCES webhooks (id) ON DELETE CASCADE,
    event       TEXT    NOT NULL,
    test        INTEGER NOT NULL DEFAULT 0,
    ok          INTEGER NOT NULL,
    status_code INTEGER DEFAULT NULL,
    error       TEXT    DEFAULT NULL,
    attempts    INTEGER NOT NULL DEFAULT 1,
    duration_ms INTEGER NOT NULL DEFAULT 0,
    message     TEXT    DEFAULT NULL,
    created_at  INTEGER NOT NULL DEFAULT (unixepoch())
);
CREATE INDEX idx_webhook_deliveries_webhook ON webhook_deliveries (webhook_id, id);
