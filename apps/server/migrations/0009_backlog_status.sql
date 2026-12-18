-- Goals, projects and tasks get a 'backlog' status, which is also their new default, and it
-- replaces 'draft' for goals and projects (routines keep their 'draft'). The Backlog page lists
-- only projects and tasks in it. Existing goals and projects in 'draft', projects in 'todo' and
-- unpinned tasks in 'todo' move to it; pinned tasks (on the Board) stay 'todo'.
-- SQLite can't alter a CHECK, so the three tables are rebuilt like 0005, with foreign keys off
-- (see db::migrate), keeping each row's number and recreating 0008's number index and insert
-- trigger, the only index and trigger each of them has.
CREATE TEMP TABLE migration_check (ok INTEGER NOT NULL CHECK (ok));
INSERT INTO migration_check SELECT NOT foreign_keys FROM pragma_foreign_keys;

CREATE TABLE goals_new (
    id          INTEGER PRIMARY KEY,
    name        TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    status      TEXT NOT NULL DEFAULT 'backlog'
        CHECK (status IN ('backlog', 'formalized', 'in_progress', 'paused', 'blocked', 'done', 'cancelled')),
    color       TEXT NOT NULL DEFAULT 'violet'
        CHECK (color IN ('red', 'orange', 'yellow', 'green', 'teal', 'blue', 'violet', 'pink')),
    pinned      INTEGER NOT NULL DEFAULT 0 CHECK (pinned IN (0, 1)),
    pinned_at   TEXT,
    created_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    updated_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    number      INTEGER,
    CHECK ((pinned = 1) = (pinned_at IS NOT NULL))
);

INSERT INTO goals_new (
    id, name, description, status, color, pinned, pinned_at, created_at, updated_at, number
)
SELECT
    id, name, description, CASE status WHEN 'draft' THEN 'backlog' ELSE status END,
    color, pinned, pinned_at, created_at, updated_at, number
FROM goals;

DROP TABLE goals;
ALTER TABLE goals_new RENAME TO goals;
CREATE UNIQUE INDEX goals_number ON goals (number);
CREATE TRIGGER goals_number AFTER INSERT ON goals WHEN NEW.number IS NULL BEGIN
    INSERT INTO item_numbers (number) VALUES (NULL);
    UPDATE goals SET number = last_insert_rowid() WHERE id = NEW.id;
END;

CREATE TABLE projects_new (
    id                INTEGER PRIMARY KEY,
    name              TEXT NOT NULL,
    description       TEXT NOT NULL DEFAULT '',
    status            TEXT NOT NULL DEFAULT 'backlog'
        CHECK (status IN ('backlog', 'todo', 'in_progress', 'paused', 'blocked', 'done', 'cancelled')),
    parent_goal_id    INTEGER REFERENCES goals (id) ON DELETE CASCADE,
    parent_project_id INTEGER REFERENCES projects (id) ON DELETE CASCADE,
    pinned            INTEGER NOT NULL DEFAULT 0 CHECK (pinned IN (0, 1)),
    pinned_at         TEXT,
    backlog_list_id   INTEGER REFERENCES backlog_lists (id) ON DELETE SET NULL,
    backlog_position  INTEGER,
    created_at        TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    updated_at        TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    position          INTEGER NOT NULL DEFAULT 0,
    number            INTEGER,
    CHECK (parent_goal_id IS NULL OR parent_project_id IS NULL),
    CHECK ((pinned = 1) = (pinned_at IS NOT NULL))
);

INSERT INTO projects_new (
    id, name, description, status, parent_goal_id, parent_project_id, pinned, pinned_at,
    backlog_list_id, backlog_position, created_at, updated_at, position, number
)
SELECT
    id, name, description, CASE WHEN status IN ('draft', 'todo') THEN 'backlog' ELSE status END,
    parent_goal_id, parent_project_id, pinned, pinned_at,
    backlog_list_id, backlog_position, created_at, updated_at, position, number
FROM projects;

DROP TABLE projects;
ALTER TABLE projects_new RENAME TO projects;
CREATE UNIQUE INDEX projects_number ON projects (number);
CREATE TRIGGER projects_number AFTER INSERT ON projects WHEN NEW.number IS NULL BEGIN
    INSERT INTO item_numbers (number) VALUES (NULL);
    UPDATE projects SET number = last_insert_rowid() WHERE id = NEW.id;
END;

CREATE TABLE tasks_new (
    id                INTEGER PRIMARY KEY,
    name              TEXT NOT NULL,
    description       TEXT NOT NULL DEFAULT '',
    status            TEXT NOT NULL DEFAULT 'backlog'
        CHECK (status IN ('backlog', 'todo', 'in_progress', 'paused', 'blocked', 'done', 'cancelled')),
    parent_goal_id    INTEGER REFERENCES goals (id) ON DELETE CASCADE,
    parent_project_id INTEGER REFERENCES projects (id) ON DELETE CASCADE,
    deadline          TEXT CHECK (deadline IS NULL OR deadline GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]'),
    pinned            INTEGER NOT NULL DEFAULT 0 CHECK (pinned IN (0, 1)),
    pinned_at         TEXT,
    backlog_list_id   INTEGER REFERENCES backlog_lists (id) ON DELETE SET NULL,
    backlog_position  INTEGER,
    created_at        TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    updated_at        TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    position          INTEGER NOT NULL DEFAULT 0,
    number            INTEGER,
    CHECK (parent_goal_id IS NULL OR parent_project_id IS NULL),
    CHECK ((pinned = 1) = (pinned_at IS NOT NULL))
);

INSERT INTO tasks_new (
    id, name, description, status, parent_goal_id, parent_project_id, deadline, pinned, pinned_at,
    backlog_list_id, backlog_position, created_at, updated_at, position, number
)
SELECT
    id, name, description, CASE WHEN status = 'todo' AND NOT pinned THEN 'backlog' ELSE status END,
    parent_goal_id, parent_project_id, deadline, pinned, pinned_at,
    backlog_list_id, backlog_position, created_at, updated_at, position, number
FROM tasks;

DROP TABLE tasks;
ALTER TABLE tasks_new RENAME TO tasks;
CREATE UNIQUE INDEX tasks_number ON tasks (number);
CREATE TRIGGER tasks_number AFTER INSERT ON tasks WHEN NEW.number IS NULL BEGIN
    INSERT INTO item_numbers (number) VALUES (NULL);
    UPDATE tasks SET number = last_insert_rowid() WHERE id = NEW.id;
END;

INSERT INTO migration_check SELECT count(*) = 0 FROM pragma_foreign_key_check;
DROP TABLE migration_check;
