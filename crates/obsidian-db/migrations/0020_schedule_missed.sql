ALTER TABLE schedules ADD COLUMN missed_policy TEXT NOT NULL DEFAULT 'skip';
ALTER TABLE schedules ADD COLUMN expired INTEGER NOT NULL DEFAULT 0;

INSERT INTO schedule_runs (schedule_id, started_at, finished_at, status, message)
SELECT id, unixepoch(), unixepoch(), 'missed', 'Never ran: its date had already passed'
FROM schedules
WHERE enabled = 1 AND next_run_at IS NULL AND schedule_json LIKE '%"kind":"once"%';

UPDATE schedules SET enabled = 0, expired = 1
WHERE enabled = 1 AND next_run_at IS NULL AND schedule_json LIKE '%"kind":"once"%';
