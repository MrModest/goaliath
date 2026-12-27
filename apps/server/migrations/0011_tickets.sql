-- 0011: goals, projects, tasks and routines become one tickets table; every primary key becomes a
-- UUIDv7 stored as lowercase text. Rebuild with foreign keys off, like 0005 and 0009.
-- Needs uuid7_at(ms), which db::migrate registers on its connection from the uuid crate
-- (Uuid::new_v7). Without it the migration fails with "no such function" and changes nothing.
-- No column has an id default: after this migration the server generates ids with Uuid::now_v7().
CREATE TEMP TABLE migration_check (ok INTEGER NOT NULL CHECK (ok));
INSERT INTO migration_check SELECT NOT foreign_keys FROM pragma_foreign_keys;

CREATE TEMP TABLE before_counts AS
SELECT 'goal' AS name, count(*) AS n FROM goals
UNION ALL SELECT 'project', count(*) FROM projects
UNION ALL SELECT 'task', count(*) FROM tasks
UNION ALL SELECT 'routine', count(*) FROM routines
UNION ALL SELECT 'steps', count(*) FROM steps
UNION ALL SELECT 'step_environments', count(*) FROM step_environments
UNION ALL SELECT 'environments', count(*) FROM environments
UNION ALL SELECT 'routine_ticks', count(*) FROM routine_ticks
UNION ALL SELECT 'comments', count(*) FROM comments
UNION ALL SELECT 'labels', count(*) FROM labels
UNION ALL SELECT 'item_labels', count(*) FROM item_labels
UNION ALL SELECT 'spaces', count(*) FROM spaces
UNION ALL SELECT 'item_spaces', count(*) FROM item_spaces
UNION ALL SELECT 'links', count(*) FROM links
UNION ALL SELECT 'backlog_lists', count(*) FROM backlog_lists
UNION ALL SELECT 'backlog_entries', count(*) FROM (
    SELECT id FROM projects WHERE backlog_list_id IS NOT NULL OR backlog_position IS NOT NULL
    UNION ALL SELECT id FROM tasks WHERE backlog_list_id IS NOT NULL OR backlog_position IS NOT NULL);

-- 1. Old id -> new UUIDv7, for every table that gets one. The timestamp starts from the row's
-- created_at (ticked_at for ticks, the migration time for tables without either) and is made
-- strictly increasing in old-id order within each table: ms = r + running max(created_ms - r),
-- which is the smallest strictly increasing sequence >= created_ms. So within a table, UUID order
-- equals old id order, whatever the random bits. Ticks had no id; their order is
-- (ticked_at, routine, date), and old_id is their rowid, used only for the joins below.
-- Materialized, so uuid7_at runs once per row.
CREATE TEMP TABLE id_src AS
SELECT 'goal' AS tbl, id AS old_id, id AS ord, unixepoch(created_at) * 1000 AS ms FROM goals
UNION ALL SELECT 'project', id, id, unixepoch(created_at) * 1000 FROM projects
UNION ALL SELECT 'task', id, id, unixepoch(created_at) * 1000 FROM tasks
UNION ALL SELECT 'routine', id, id, unixepoch(created_at) * 1000 FROM routines
UNION ALL SELECT 'step', id, id, unixepoch(created_at) * 1000 FROM steps
UNION ALL SELECT 'comment', id, id, unixepoch(created_at) * 1000 FROM comments
UNION ALL SELECT 'link', id, id, unixepoch(created_at) * 1000 FROM links
UNION ALL SELECT 'backlog_list', id, id, unixepoch(created_at) * 1000 FROM backlog_lists
UNION ALL SELECT 'environment', id, id, unixepoch() * 1000 FROM environments
UNION ALL SELECT 'label', id, id, unixepoch() * 1000 FROM labels
UNION ALL SELECT 'space', id, id, unixepoch() * 1000 FROM spaces
UNION ALL SELECT 'tick', rowid, row_number() OVER (ORDER BY ticked_at, routine_id, date), unixepoch(ticked_at) * 1000 FROM routine_ticks;
CREATE TEMP TABLE id_map AS
SELECT tbl, old_id, uuid7_at(r + max(ms - r) OVER (PARTITION BY tbl ORDER BY ord ROWS UNBOUNDED PRECEDING)) AS id
FROM (SELECT tbl, old_id, ord, ms, row_number() OVER (PARTITION BY tbl ORDER BY ord) AS r FROM id_src);
CREATE UNIQUE INDEX temp.id_map_old ON id_map (tbl, old_id);
CREATE UNIQUE INDEX temp.id_map_new ON id_map (id);
INSERT INTO migration_check SELECT count(*) = (SELECT count(*) FROM id_src) FROM id_map WHERE id GLOB '????????-????-7???-[89ab]???-????????????';

-- 2. Key sequence. One row per realm; '' is the single implicit realm until realms exist.
CREATE TABLE key_sequences (
    realm       TEXT PRIMARY KEY NOT NULL,
    last_number INTEGER NOT NULL CHECK (last_number >= 0)
);
INSERT INTO key_sequences (realm, last_number)
SELECT '', max(
    coalesce((SELECT seq FROM sqlite_sequence WHERE name = 'item_numbers'), 0),
    coalesce((SELECT max(number) FROM (SELECT number FROM goals UNION ALL SELECT number FROM projects UNION ALL SELECT number FROM tasks)), 0));
-- Existing routines get the next numbers, in creation order.
CREATE TEMP TABLE routine_numbers AS
SELECT id AS old_id, (SELECT last_number FROM key_sequences) + row_number() OVER (ORDER BY created_at, id) AS number
FROM routines;
UPDATE key_sequences SET last_number = last_number + (SELECT count(*) FROM routine_numbers);

-- 3. Tickets. Routines in 'draft' move to 'backlog', the word every ticket type now shares (0009
-- did the same for goals and projects).
CREATE TABLE tickets (
    id          TEXT PRIMARY KEY NOT NULL,
    type        TEXT NOT NULL CHECK (type IN ('goal', 'project', 'task', 'routine')),
    number      INTEGER,
    name        TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    status      TEXT NOT NULL,
    parent_id   TEXT REFERENCES tickets (id) ON DELETE SET NULL, -- the server refuses to delete a parent
    position    INTEGER NOT NULL DEFAULT 0,
    deadline    TEXT CHECK (deadline IS NULL OR deadline GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]'),
    pinned      INTEGER NOT NULL DEFAULT 0 CHECK (pinned IN (0, 1)),
    pinned_at   TEXT,
    created_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    updated_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    CHECK ((pinned = 1) = (pinned_at IS NOT NULL)),
    CHECK (parent_id IS NULL OR parent_id <> id)
);
INSERT INTO tickets (id, type, number, name, description, status, position, pinned, pinned_at, created_at, updated_at)
SELECT m.id, 'goal', g.number, g.name, g.description, g.status, 0, g.pinned, g.pinned_at, g.created_at, g.updated_at
FROM goals g JOIN id_map m ON m.tbl = 'goal' AND m.old_id = g.id;
INSERT INTO tickets (id, type, number, name, description, status, parent_id, position, pinned, pinned_at, created_at, updated_at)
SELECT m.id, 'project', p.number, p.name, p.description, p.status, coalesce(pg.id, pp.id), p.position, p.pinned, p.pinned_at, p.created_at, p.updated_at
FROM projects p JOIN id_map m ON m.tbl = 'project' AND m.old_id = p.id
LEFT JOIN id_map pg ON pg.tbl = 'goal' AND pg.old_id = p.parent_goal_id
LEFT JOIN id_map pp ON pp.tbl = 'project' AND pp.old_id = p.parent_project_id;
INSERT INTO tickets (id, type, number, name, description, status, parent_id, position, deadline, pinned, pinned_at, created_at, updated_at)
SELECT m.id, 'task', t.number, t.name, t.description, t.status, coalesce(pg.id, pp.id), t.position, t.deadline, t.pinned, t.pinned_at, t.created_at, t.updated_at
FROM tasks t JOIN id_map m ON m.tbl = 'task' AND m.old_id = t.id
LEFT JOIN id_map pg ON pg.tbl = 'goal' AND pg.old_id = t.parent_goal_id
LEFT JOIN id_map pp ON pp.tbl = 'project' AND pp.old_id = t.parent_project_id;
INSERT INTO tickets (id, type, number, name, description, status, parent_id, position, pinned, pinned_at, created_at, updated_at)
SELECT m.id, 'routine', n.number, r.name, r.description, CASE r.status WHEN 'draft' THEN 'backlog' ELSE r.status END, coalesce(pg.id, pp.id), r.position, r.pinned, r.pinned_at, r.created_at, r.updated_at
FROM routines r JOIN id_map m ON m.tbl = 'routine' AND m.old_id = r.id
JOIN routine_numbers n ON n.old_id = r.id
LEFT JOIN id_map pg ON pg.tbl = 'goal' AND pg.old_id = r.parent_goal_id
LEFT JOIN id_map pp ON pp.tbl = 'project' AND pp.old_id = r.parent_project_id;

CREATE TABLE routine_schedules (
    ticket_id     TEXT PRIMARY KEY NOT NULL REFERENCES tickets (id) ON DELETE CASCADE,
    weekdays      INTEGER NOT NULL DEFAULT 127 CHECK (weekdays BETWEEN 0 AND 127),
    every_n_weeks INTEGER NOT NULL DEFAULT 1 CHECK (every_n_weeks >= 1),
    anchor_date   TEXT NOT NULL DEFAULT (date('now', 'localtime'))
        CHECK (anchor_date GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]'),
    time          TEXT CHECK (time IS NULL OR time GLOB '[0-2][0-9]:[0-5][0-9]')
);
INSERT INTO routine_schedules (ticket_id, weekdays, every_n_weeks, anchor_date, time)
SELECT m.id, r.weekdays, r.every_n_weeks, r.anchor_date, r.time
FROM routines r JOIN id_map m ON m.tbl = 'routine' AND m.old_id = r.id;

-- One tick per routine per day; no row = skip. The server checks that ticket_id is a routine.
CREATE TABLE routine_ticks_new (
    id        TEXT PRIMARY KEY NOT NULL,
    ticket_id TEXT NOT NULL REFERENCES tickets (id) ON DELETE CASCADE,
    date      TEXT NOT NULL CHECK (date GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]'),
    value     TEXT NOT NULL CHECK (value IN ('success', 'fail')),
    ticked_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    UNIQUE (ticket_id, date)
);
INSERT INTO routine_ticks_new (id, ticket_id, date, value, ticked_at)
SELECT i.id, m.id, k.date, k.value, k.ticked_at
FROM routine_ticks k JOIN id_map i ON i.tbl = 'tick' AND i.old_id = k.rowid
JOIN id_map m ON m.tbl = 'routine' AND m.old_id = k.routine_id;

-- 4. Environments, steps and their join table.
CREATE TABLE environments_new (
    id    TEXT PRIMARY KEY NOT NULL,
    name  TEXT NOT NULL,
    icon  TEXT,
    color TEXT
);
INSERT INTO environments_new (id, name, icon, color)
SELECT m.id, e.name, e.icon, e.color FROM environments e JOIN id_map m ON m.tbl = 'environment' AND m.old_id = e.id;

CREATE TABLE steps_new (
    id         TEXT PRIMARY KEY NOT NULL,
    ticket_id  TEXT NOT NULL REFERENCES tickets (id) ON DELETE CASCADE,
    text       TEXT NOT NULL,
    status     TEXT NOT NULL DEFAULT 'todo' CHECK (status IN ('todo', 'wip', 'done', 'skip')),
    due        TEXT CHECK (due IS NULL OR due GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]'),
    position   INTEGER NOT NULL DEFAULT 0,
    pinned     INTEGER NOT NULL DEFAULT 0 CHECK (pinned IN (0, 1)),
    pinned_at  TEXT,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    CHECK ((pinned = 1) = (pinned_at IS NOT NULL))
);
INSERT INTO steps_new (id, ticket_id, text, status, due, position, pinned, pinned_at, created_at, updated_at)
SELECT m.id, t.id, s.text, s.status, s.due, s.position, s.pinned, s.pinned_at, s.created_at, s.updated_at
FROM steps s JOIN id_map m ON m.tbl = 'step' AND m.old_id = s.id
JOIN id_map t ON t.tbl = 'task' AND t.old_id = s.task_id;

CREATE TABLE step_environments_new (
    step_id        TEXT NOT NULL REFERENCES steps (id) ON DELETE CASCADE,
    environment_id TEXT NOT NULL REFERENCES environments (id) ON DELETE CASCADE,
    PRIMARY KEY (step_id, environment_id)
);
INSERT INTO step_environments_new (step_id, environment_id)
SELECT s.id, e.id FROM step_environments se
JOIN id_map s ON s.tbl = 'step' AND s.old_id = se.step_id
JOIN id_map e ON e.tbl = 'environment' AND e.old_id = se.environment_id;

-- 5. Comments, labels, spaces, links.
CREATE TABLE ticket_comments (
    id         TEXT PRIMARY KEY NOT NULL,
    ticket_id  TEXT NOT NULL REFERENCES tickets (id) ON DELETE CASCADE,
    body       TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
);
INSERT INTO ticket_comments (id, ticket_id, body, created_at, updated_at)
SELECT m.id, o.id, c.body, c.created_at, c.updated_at
FROM comments c JOIN id_map m ON m.tbl = 'comment' AND m.old_id = c.id
JOIN id_map o ON (o.tbl, o.old_id) IN (VALUES ('goal', c.goal_id), ('project', c.project_id), ('task', c.task_id), ('routine', c.routine_id));

CREATE TABLE labels_new (
    id   TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL UNIQUE COLLATE NOCASE
);
INSERT INTO labels_new (id, name) SELECT m.id, l.name FROM labels l JOIN id_map m ON m.tbl = 'label' AND m.old_id = l.id;
CREATE TABLE ticket_labels (
    ticket_id TEXT NOT NULL REFERENCES tickets (id) ON DELETE CASCADE,
    label_id  TEXT NOT NULL REFERENCES labels (id) ON DELETE CASCADE,
    PRIMARY KEY (ticket_id, label_id)
);
INSERT INTO ticket_labels (ticket_id, label_id)
SELECT o.id, l.id FROM item_labels il
JOIN id_map l ON l.tbl = 'label' AND l.old_id = il.label_id
JOIN id_map o ON (o.tbl, o.old_id) IN (VALUES ('goal', il.goal_id), ('project', il.project_id), ('task', il.task_id));

CREATE TABLE spaces_new (
    id   TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL UNIQUE COLLATE NOCASE
);
INSERT INTO spaces_new (id, name) SELECT m.id, s.name FROM spaces s JOIN id_map m ON m.tbl = 'space' AND m.old_id = s.id;
CREATE TABLE ticket_spaces (
    ticket_id TEXT NOT NULL REFERENCES tickets (id) ON DELETE CASCADE,
    space_id  TEXT NOT NULL REFERENCES spaces (id) ON DELETE CASCADE,
    PRIMARY KEY (ticket_id, space_id)
);
INSERT INTO ticket_spaces (ticket_id, space_id)
SELECT o.id, s.id FROM item_spaces i
JOIN id_map s ON s.tbl = 'space' AND s.old_id = i.space_id
JOIN id_map o ON (o.tbl, o.old_id) IN (VALUES ('goal', i.goal_id), ('project', i.project_id), ('task', i.task_id));

-- Symmetric links (relates_to) are stored with the smaller id first, now by UUID.
CREATE TABLE ticket_links (
    id         TEXT PRIMARY KEY NOT NULL,
    type       TEXT NOT NULL,
    from_id    TEXT NOT NULL REFERENCES tickets (id) ON DELETE CASCADE,
    to_id      TEXT NOT NULL REFERENCES tickets (id) ON DELETE CASCADE,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    UNIQUE (type, from_id, to_id),
    CHECK (from_id <> to_id)
);
INSERT INTO ticket_links (id, type, from_id, to_id, created_at)
SELECT m.id, l.type,
    CASE WHEN l.type = 'relates_to' THEN min(f.id, t.id) ELSE f.id END,
    CASE WHEN l.type = 'relates_to' THEN max(f.id, t.id) ELSE t.id END,
    l.created_at
FROM links l JOIN id_map m ON m.tbl = 'link' AND m.old_id = l.id
JOIN id_map f ON f.tbl = l.from_kind AND f.old_id = l.from_id
JOIN id_map t ON t.tbl = l.to_kind AND t.old_id = l.to_id;

-- 6. Backlog lists and placement.
CREATE TABLE backlog_lists_new (
    id         TEXT PRIMARY KEY NOT NULL,
    name       TEXT NOT NULL,
    position   INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
);
INSERT INTO backlog_lists_new (id, name, position, created_at)
SELECT m.id, b.name, b.position, b.created_at FROM backlog_lists b JOIN id_map m ON m.tbl = 'backlog_list' AND m.old_id = b.id;
-- Where a project or task sits when its status is backlog. NULL list_id = the general Backlog;
-- NULL position sorts last. No row = general Backlog, position NULL.
CREATE TABLE backlog_entries (
    ticket_id TEXT PRIMARY KEY NOT NULL REFERENCES tickets (id) ON DELETE CASCADE,
    list_id   TEXT REFERENCES backlog_lists (id) ON DELETE SET NULL,
    position  INTEGER
);
INSERT INTO backlog_entries (ticket_id, list_id, position)
SELECT m.id, l.id, x.backlog_position FROM (
    SELECT 'project' AS tbl, id, backlog_list_id, backlog_position FROM projects
    UNION ALL SELECT 'task', id, backlog_list_id, backlog_position FROM tasks
) x JOIN id_map m ON m.tbl = x.tbl AND m.old_id = x.id
LEFT JOIN id_map l ON l.tbl = 'backlog_list' AND l.old_id = x.backlog_list_id
WHERE x.backlog_list_id IS NOT NULL OR x.backlog_position IS NOT NULL;

-- 7. Drop the old tables (their indexes and triggers go with them), then rename.
DROP TABLE comments;
DROP TABLE item_labels;
DROP TABLE item_spaces;
DROP TABLE links;
DROP TABLE step_environments;
DROP TABLE steps;
DROP TABLE routine_ticks;
DROP TABLE routines;
DROP TABLE tasks;
DROP TABLE projects;
DROP TABLE goals;
DROP TABLE labels;
DROP TABLE spaces;
DROP TABLE environments;
DROP TABLE backlog_lists;
DROP TABLE item_numbers;
ALTER TABLE environments_new RENAME TO environments;
ALTER TABLE steps_new RENAME TO steps;
ALTER TABLE step_environments_new RENAME TO step_environments;
ALTER TABLE routine_ticks_new RENAME TO routine_ticks;
ALTER TABLE labels_new RENAME TO labels;
ALTER TABLE spaces_new RENAME TO spaces;
ALTER TABLE backlog_lists_new RENAME TO backlog_lists;

-- 8. Indexes and the key trigger.
CREATE UNIQUE INDEX tickets_number ON tickets (number);
CREATE INDEX tickets_by_parent ON tickets (parent_id);
CREATE INDEX steps_by_ticket ON steps (ticket_id);
CREATE INDEX step_environments_by_environment ON step_environments (environment_id);
CREATE INDEX ticket_comments_by_ticket ON ticket_comments (ticket_id);
CREATE INDEX ticket_labels_by_label ON ticket_labels (label_id);
CREATE INDEX ticket_spaces_by_space ON ticket_spaces (space_id);
CREATE INDEX ticket_links_from ON ticket_links (from_id);
CREATE INDEX ticket_links_to ON ticket_links (to_id);
CREATE INDEX backlog_entries_by_list ON backlog_entries (list_id);

-- Every new ticket takes the next number of its realm's sequence, whichever code path inserts
-- it. A row inserted with a number keeps it. Numbers are never handed out twice.
CREATE TRIGGER tickets_number AFTER INSERT ON tickets WHEN NEW.number IS NULL BEGIN
    UPDATE key_sequences SET last_number = last_number + 1 WHERE realm = '';
    UPDATE tickets SET number = (SELECT last_number FROM key_sequences WHERE realm = '') WHERE id = NEW.id;
END;

-- 9. Checks: a failure aborts the whole migration.
INSERT INTO migration_check SELECT (SELECT n FROM before_counts WHERE name = 'goal') = (SELECT count(*) FROM tickets WHERE type = 'goal');
INSERT INTO migration_check SELECT (SELECT n FROM before_counts WHERE name = 'project') = (SELECT count(*) FROM tickets WHERE type = 'project');
INSERT INTO migration_check SELECT (SELECT n FROM before_counts WHERE name = 'task') = (SELECT count(*) FROM tickets WHERE type = 'task');
INSERT INTO migration_check SELECT (SELECT n FROM before_counts WHERE name = 'routine') = (SELECT count(*) FROM tickets WHERE type = 'routine');
INSERT INTO migration_check SELECT (SELECT n FROM before_counts WHERE name = 'routine') = (SELECT count(*) FROM routine_schedules);
INSERT INTO migration_check SELECT n = (SELECT count(*) FROM steps) FROM before_counts WHERE name = 'steps';
INSERT INTO migration_check SELECT n = (SELECT count(*) FROM step_environments) FROM before_counts WHERE name = 'step_environments';
INSERT INTO migration_check SELECT n = (SELECT count(*) FROM environments) FROM before_counts WHERE name = 'environments';
INSERT INTO migration_check SELECT n = (SELECT count(*) FROM routine_ticks) FROM before_counts WHERE name = 'routine_ticks';
INSERT INTO migration_check SELECT n = (SELECT count(*) FROM ticket_comments) FROM before_counts WHERE name = 'comments';
INSERT INTO migration_check SELECT n = (SELECT count(*) FROM labels) FROM before_counts WHERE name = 'labels';
INSERT INTO migration_check SELECT n = (SELECT count(*) FROM ticket_labels) FROM before_counts WHERE name = 'item_labels';
INSERT INTO migration_check SELECT n = (SELECT count(*) FROM spaces) FROM before_counts WHERE name = 'spaces';
INSERT INTO migration_check SELECT n = (SELECT count(*) FROM ticket_spaces) FROM before_counts WHERE name = 'item_spaces';
INSERT INTO migration_check SELECT n = (SELECT count(*) FROM ticket_links) FROM before_counts WHERE name = 'links';
INSERT INTO migration_check SELECT n = (SELECT count(*) FROM backlog_lists) FROM before_counts WHERE name = 'backlog_lists';
INSERT INTO migration_check SELECT n = (SELECT count(*) FROM backlog_entries) FROM before_counts WHERE name = 'backlog_entries';
INSERT INTO migration_check SELECT count(*) = 0 FROM tickets WHERE number IS NULL;
INSERT INTO migration_check SELECT count(*) = 0 FROM tickets WHERE status = 'draft';
INSERT INTO migration_check SELECT last_number >= (SELECT coalesce(max(number), 0) FROM tickets) FROM key_sequences;
INSERT INTO migration_check SELECT count(*) = 0 FROM pragma_foreign_key_check;

DROP TABLE migration_check;
DROP TABLE before_counts;
DROP TABLE id_src;
DROP TABLE id_map;
DROP TABLE routine_numbers;
