-- Goaliath schema. Conventions:
--   ids: INTEGER PRIMARY KEY
--   dates: TEXT 'YYYY-MM-DD' (server local date)
--   timestamps: TEXT RFC3339 UTC, e.g. '2026-12-07T09:12:00Z'
--   booleans: INTEGER 0/1
--   pinned_at is set iff pinned = 1 (server sets it when pinning, clears when unpinning)
--   updated_at is set by the server on every UPDATE (no triggers)
-- sqlx's SqliteConnectOptions turns foreign_keys ON by default; the cascades rely on it.

CREATE TABLE environments (
    id    INTEGER PRIMARY KEY,
    name  TEXT NOT NULL,
    emoji TEXT NOT NULL
);

INSERT INTO environments (name, emoji) VALUES
    ('Home', '🏠'),
    ('Computer', '💻'),
    ('Phone', '📞'),
    ('Town', '🏙️');

CREATE TABLE backlog_lists (
    id         INTEGER PRIMARY KEY,
    name       TEXT NOT NULL,
    position   INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
);

CREATE TABLE goals (
    id          INTEGER PRIMARY KEY,
    name        TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    status      TEXT NOT NULL DEFAULT 'draft'
        CHECK (status IN ('draft', 'formalized', 'in_progress', 'paused', 'blocked', 'done', 'cancelled')),
    color       TEXT NOT NULL DEFAULT 'violet'
        CHECK (color IN ('red', 'orange', 'yellow', 'green', 'teal', 'blue', 'violet', 'pink')),
    pinned      INTEGER NOT NULL DEFAULT 0 CHECK (pinned IN (0, 1)),
    pinned_at   TEXT,
    created_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    updated_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    CHECK ((pinned = 1) = (pinned_at IS NOT NULL))
);

-- Parent is exactly one of: a goal, a project.
-- backlog_list_id NULL = general Backlog. backlog_position NULL sorts last (by created_at).
CREATE TABLE projects (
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
    CHECK ((parent_goal_id IS NULL) <> (parent_project_id IS NULL)),
    CHECK ((pinned = 1) = (pinned_at IS NOT NULL))
);

-- Parent is a goal, a project, or none (both NULL).
CREATE TABLE tasks (
    id                INTEGER PRIMARY KEY,
    name              TEXT NOT NULL,
    description       TEXT NOT NULL DEFAULT '',
    status            TEXT NOT NULL DEFAULT 'todo'
        CHECK (status IN ('todo', 'in_progress', 'paused', 'blocked', 'done', 'cancelled')),
    parent_goal_id    INTEGER REFERENCES goals (id) ON DELETE CASCADE,
    parent_project_id INTEGER REFERENCES projects (id) ON DELETE CASCADE,
    deadline          TEXT CHECK (deadline IS NULL OR deadline GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]'),
    pinned            INTEGER NOT NULL DEFAULT 0 CHECK (pinned IN (0, 1)),
    pinned_at         TEXT,
    backlog_list_id   INTEGER REFERENCES backlog_lists (id) ON DELETE SET NULL,
    backlog_position  INTEGER,
    created_at        TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    updated_at        TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    CHECK (parent_goal_id IS NULL OR parent_project_id IS NULL),
    CHECK ((pinned = 1) = (pinned_at IS NOT NULL))
);

CREATE TABLE steps (
    id             INTEGER PRIMARY KEY,
    task_id        INTEGER NOT NULL REFERENCES tasks (id) ON DELETE CASCADE,
    text           TEXT NOT NULL,
    status         TEXT NOT NULL DEFAULT 'todo' CHECK (status IN ('todo', 'wip', 'done', 'skip')),
    due        TEXT CHECK (due IS NULL OR due GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]'),
    position   INTEGER NOT NULL DEFAULT 0,
    pinned     INTEGER NOT NULL DEFAULT 0 CHECK (pinned IN (0, 1)),
    pinned_at  TEXT,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    CHECK ((pinned = 1) = (pinned_at IS NOT NULL))
);

-- A step can apply to any number of environments.
CREATE TABLE step_environments (
    step_id        INTEGER NOT NULL REFERENCES steps (id) ON DELETE CASCADE,
    environment_id INTEGER NOT NULL REFERENCES environments (id) ON DELETE CASCADE,
    PRIMARY KEY (step_id, environment_id)
);

CREATE INDEX step_environments_by_environment ON step_environments (environment_id);

-- weekdays: bitmask, bit 0 = Monday ... bit 6 = Sunday (127 = every day).
-- anchor_date: any date in a week where the routine is "on" (matters only when every_n_weeks > 1).
-- time: 'HH:MM', display only.
CREATE TABLE routines (
    id                INTEGER PRIMARY KEY,
    name              TEXT NOT NULL,
    description       TEXT NOT NULL DEFAULT '',
    status            TEXT NOT NULL DEFAULT 'building'
        CHECK (status IN ('draft', 'paused', 'building', 'accomplished', 'failed')),
    parent_goal_id    INTEGER REFERENCES goals (id) ON DELETE CASCADE,
    parent_project_id INTEGER REFERENCES projects (id) ON DELETE CASCADE,
    weekdays          INTEGER NOT NULL DEFAULT 127 CHECK (weekdays BETWEEN 0 AND 127),
    every_n_weeks     INTEGER NOT NULL DEFAULT 1 CHECK (every_n_weeks >= 1),
    anchor_date       TEXT NOT NULL DEFAULT (date('now', 'localtime'))
        CHECK (anchor_date GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]'),
    time              TEXT CHECK (time IS NULL OR time GLOB '[0-2][0-9]:[0-5][0-9]'),
    pinned            INTEGER NOT NULL DEFAULT 0 CHECK (pinned IN (0, 1)),
    pinned_at         TEXT,
    created_at        TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    updated_at        TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    CHECK ((parent_goal_id IS NULL) <> (parent_project_id IS NULL)),
    CHECK ((pinned = 1) = (pinned_at IS NOT NULL))
);

-- One row per recorded day. No row = skip. The end-of-day job records 'fail' for
-- scheduled days of building routines left unticked (see docs/SPEC.md).
CREATE TABLE routine_ticks (
    routine_id INTEGER NOT NULL REFERENCES routines (id) ON DELETE CASCADE,
    date       TEXT NOT NULL CHECK (date GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]'),
    value      TEXT NOT NULL CHECK (value IN ('success', 'fail')),
    ticked_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    PRIMARY KEY (routine_id, date)
);

-- Exactly one owner.
CREATE TABLE comments (
    id         INTEGER PRIMARY KEY,
    goal_id    INTEGER REFERENCES goals (id) ON DELETE CASCADE,
    project_id INTEGER REFERENCES projects (id) ON DELETE CASCADE,
    task_id    INTEGER REFERENCES tasks (id) ON DELETE CASCADE,
    routine_id INTEGER REFERENCES routines (id) ON DELETE CASCADE,
    body       TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    CHECK ((goal_id IS NOT NULL) + (project_id IS NOT NULL) + (task_id IS NOT NULL) + (routine_id IS NOT NULL) = 1)
);

-- Server key/value state, e.g. 'routine_last_processed' = last date the routine job finished.
CREATE TABLE meta (
    key   TEXT PRIMARY KEY NOT NULL,
    value TEXT NOT NULL
);
