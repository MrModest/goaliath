CREATE TABLE step_environments (
    step_id        INTEGER NOT NULL REFERENCES steps (id) ON DELETE CASCADE,
    environment_id INTEGER NOT NULL REFERENCES environments (id) ON DELETE CASCADE,
    PRIMARY KEY (step_id, environment_id)
);

INSERT INTO step_environments (step_id, environment_id)
SELECT id, environment_id FROM steps WHERE environment_id IS NOT NULL;

ALTER TABLE steps DROP COLUMN environment_id;

CREATE INDEX step_environments_by_environment ON step_environments (environment_id);
