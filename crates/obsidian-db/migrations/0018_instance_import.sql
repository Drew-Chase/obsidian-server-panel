ALTER TABLE instances ADD COLUMN imported INTEGER NOT NULL DEFAULT 0;
ALTER TABLE instances ADD COLUMN script_ack_digest TEXT;
ALTER TABLE instances ADD COLUMN script_ack_by INTEGER;
ALTER TABLE instances ADD COLUMN script_ack_at INTEGER;
