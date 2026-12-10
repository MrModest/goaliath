-- A project's parent is a goal, a project, or none (both NULL), like tasks.
-- SQLite can't alter a CHECK, so the table is rebuilt (sqlite.org/lang_altertable.html#otheralter).
-- db::migrate runs migrations with foreign_keys OFF: with it ON, dropping the old table would
-- cascade-delete every child row. sqlx keeps each SQLite migration in a transaction (it ignores
-- "-- no-transaction"), where the pragma can't be changed, so the guard below fails loudly instead.
CREATE TEMP TABLE migration_check (ok INTEGER NOT NULL CHECK (ok));
INSERT INTO migration_check SELECT NOT foreign_keys FROM pragma_foreign_keys;

CREATE TABLE projects_new (
    id                INTEGER PRIMARY KEY,
    name              TEXT NOT NULL,
    description       TEXT NOT NULL DEFAULT '',
    status            TEXT NOT NULL DEFAULT 'todo'
        CHECK (status IN ('draft', 'todo', 'in_progress', 'paused', 'blocked', 'done', 'cancelled')),
    parent_goal_id    INTEGER REFERENCES goals (id) ON DELETE CASCADE,
    parent_project_id INTEGER REFERENCES projects (id) ON DELETE CASCADE,
    pinned            INTEGER NOT NULL DEFAULT 0 CHECK (pinned IN (0, 1)),
    pinned_at         TEXT,
    backlog_list_id   INTEGER REFERENCES backlog_lists (id) ON DELETE SET NULL,
    backlog_position  INTEGER,
    created_at        TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    updated_at        TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    position          INTEGER NOT NULL DEFAULT 0,
    CHECK (parent_goal_id IS NULL OR parent_project_id IS NULL),
    CHECK ((pinned = 1) = (pinned_at IS NOT NULL))
);

INSERT INTO projects_new (
    id, name, description, status, parent_goal_id, parent_project_id, pinned, pinned_at,
    backlog_list_id, backlog_position, created_at, updated_at, position
)
SELECT
    id, name, description, status, parent_goal_id, parent_project_id, pinned, pinned_at,
    backlog_list_id, backlog_position, created_at, updated_at, position
FROM projects;

DROP TABLE projects;
ALTER TABLE projects_new RENAME TO projects;
-- projects had no indexes or triggers of its own (0001-0004), so there is nothing to recreate.

INSERT INTO migration_check SELECT count(*) = 0 FROM pragma_foreign_key_check;
DROP TABLE migration_check;
