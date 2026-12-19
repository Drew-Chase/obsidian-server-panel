CREATE TABLE IF NOT EXISTS samples
(
    instance_id INTEGER NOT NULL,
    resolution  INTEGER NOT NULL, -- bucket width in seconds: 60, 600 or 3600
    at          INTEGER NOT NULL, -- bucket start, Unix seconds
    samples     INTEGER NOT NULL, -- resource samples behind the bucket, the weight used when rolling up
    cpu_avg     REAL    NOT NULL,
    cpu_max     REAL    NOT NULL,
    memory_avg  INTEGER NOT NULL,
    memory_max  INTEGER NOT NULL,
    players_avg REAL    DEFAULT NULL,
    players_max INTEGER DEFAULT NULL,
    tps_avg     REAL    DEFAULT NULL,
    tps_min     REAL    DEFAULT NULL,
    mspt_avg    REAL    DEFAULT NULL,
    mspt_max    REAL    DEFAULT NULL,
    PRIMARY KEY (instance_id, resolution, at)
) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS idx_samples_resolution ON samples (resolution, at);
