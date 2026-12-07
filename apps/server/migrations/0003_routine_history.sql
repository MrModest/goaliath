CREATE TABLE routine_ticks_new (
    routine_id INTEGER NOT NULL REFERENCES routines (id) ON DELETE CASCADE,
    date       TEXT NOT NULL CHECK (date GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]'),
    value      TEXT NOT NULL CHECK (value IN ('success', 'fail')),
    manual     INTEGER NOT NULL DEFAULT 0 CHECK (manual IN (0, 1)),
    ticked_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    PRIMARY KEY (routine_id, date)
);

INSERT INTO routine_ticks_new (routine_id, date, value, manual, ticked_at)
SELECT routine_id, date, CASE value WHEN 'check' THEN 'success' ELSE 'fail' END, manual, ticked_at
FROM routine_ticks WHERE value IN ('check', 'failed');

DROP TABLE routine_ticks;
ALTER TABLE routine_ticks_new RENAME TO routine_ticks;

CREATE TABLE meta (
    key   TEXT PRIMARY KEY NOT NULL,
    value TEXT NOT NULL
);
