-- Goaliath schema. Conventions:
--   ids: UUIDv7 as lowercase text. The server generates them with Uuid::now_v7(); no column has an
--     id default. The seed rows at the end build theirs in SQL.
--   dates: TEXT 'YYYY-MM-DD' (server local date)
--   timestamps: TEXT RFC3339 UTC, e.g. '2026-12-07T09:12:00Z'
--   booleans: INTEGER 0/1
--   pinned_at is set iff pinned = 1 (the server sets it when pinning and clears it when unpinning)
--   updated_at is set by the server on every UPDATE (no triggers)
-- sqlx's SqliteConnectOptions turns foreign_keys ON by default; the cascades rely on it.

-- Server state, such as the last day the routine job processed.
CREATE TABLE meta (
    key   TEXT PRIMARY KEY NOT NULL,
    value TEXT NOT NULL
);

-- Prefixes are 1 to 10 capital letters. G, T, R and P are the retired type prefixes, so an old key
-- such as T-31 can never name a ticket again.
CREATE TABLE realms (
    id         TEXT PRIMARY KEY NOT NULL,
    prefix     TEXT NOT NULL UNIQUE CHECK (
        length(prefix) BETWEEN 1 AND 10 AND prefix NOT GLOB '*[^A-Z]*' AND prefix NOT IN ('G', 'T', 'R', 'P')),
    name       TEXT NOT NULL,
    color      TEXT NOT NULL,
    position   INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
);

-- A prefix that a realm gave up, by rename or delete, is never used again, so an old key never
-- names another ticket. Old keys don't resolve either: there are no aliases.
CREATE TABLE retired_prefixes (
    prefix     TEXT PRIMARY KEY NOT NULL,
    retired_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
);

CREATE TRIGGER realms_new_prefix BEFORE INSERT ON realms
WHEN EXISTS (SELECT 1 FROM retired_prefixes WHERE prefix = NEW.prefix) BEGIN
    SELECT RAISE(ABORT, 'realm prefix is retired');
END;
CREATE TRIGGER realms_prefix_change BEFORE UPDATE OF prefix ON realms
WHEN NEW.prefix <> OLD.prefix BEGIN
    SELECT RAISE(ABORT, 'realm prefix is retired') WHERE EXISTS (SELECT 1 FROM retired_prefixes WHERE prefix = NEW.prefix);
    INSERT INTO retired_prefixes (prefix) VALUES (OLD.prefix);
END;
CREATE TRIGGER realms_delete AFTER DELETE ON realms BEGIN
    INSERT OR IGNORE INTO retired_prefixes (prefix) VALUES (OLD.prefix);
END;

-- One row per realm, keyed by realm id: the highest number handed out in that realm. The server
-- adds the row when it creates a realm.
CREATE TABLE key_sequences (
    realm       TEXT PRIMARY KEY NOT NULL,
    last_number INTEGER NOT NULL CHECK (last_number >= 0)
);

-- Goals, tasks and routines. realm_id's '' default names no realm, so an insert without realm_id
-- fails the foreign key.
CREATE TABLE tickets (
    id          TEXT PRIMARY KEY NOT NULL,
    realm_id    TEXT NOT NULL DEFAULT '' REFERENCES realms (id),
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
CREATE UNIQUE INDEX tickets_number ON tickets (realm_id, number);
CREATE INDEX tickets_by_parent ON tickets (parent_id);

-- Every new ticket takes the next number of its realm's sequence, whichever code path inserts it.
-- A row inserted with a number keeps it. Numbers are never handed out twice within a realm.
CREATE TRIGGER tickets_number AFTER INSERT ON tickets WHEN NEW.number IS NULL BEGIN
    UPDATE key_sequences SET last_number = last_number + 1 WHERE realm = NEW.realm_id;
    UPDATE tickets SET number = (SELECT last_number FROM key_sequences WHERE realm = NEW.realm_id) WHERE id = NEW.id;
END;

CREATE TABLE routine_schedules (
    ticket_id     TEXT PRIMARY KEY NOT NULL REFERENCES tickets (id) ON DELETE CASCADE,
    weekdays      INTEGER NOT NULL DEFAULT 127 CHECK (weekdays BETWEEN 0 AND 127),
    every_n_weeks INTEGER NOT NULL DEFAULT 1 CHECK (every_n_weeks >= 1),
    anchor_date   TEXT NOT NULL DEFAULT (date('now', 'localtime'))
        CHECK (anchor_date GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]'),
    time          TEXT CHECK (time IS NULL OR time GLOB '[0-2][0-9]:[0-5][0-9]')
);

-- One tick per routine per day; no row = skip. The server checks that ticket_id is a routine.
CREATE TABLE routine_ticks (
    id        TEXT PRIMARY KEY NOT NULL,
    ticket_id TEXT NOT NULL REFERENCES tickets (id) ON DELETE CASCADE,
    date      TEXT NOT NULL CHECK (date GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]'),
    value     TEXT NOT NULL CHECK (value IN ('success', 'fail')),
    ticked_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    UNIQUE (ticket_id, date)
);

CREATE TABLE environments (
    id    TEXT PRIMARY KEY NOT NULL,
    name  TEXT NOT NULL,
    icon  TEXT,
    color TEXT
);

CREATE TABLE steps (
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
CREATE INDEX steps_by_ticket ON steps (ticket_id);

CREATE TABLE step_environments (
    step_id        TEXT NOT NULL REFERENCES steps (id) ON DELETE CASCADE,
    environment_id TEXT NOT NULL REFERENCES environments (id) ON DELETE CASCADE,
    PRIMARY KEY (step_id, environment_id)
);
CREATE INDEX step_environments_by_environment ON step_environments (environment_id);

CREATE TABLE ticket_comments (
    id         TEXT PRIMARY KEY NOT NULL,
    ticket_id  TEXT NOT NULL REFERENCES tickets (id) ON DELETE CASCADE,
    body       TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
);
CREATE INDEX ticket_comments_by_ticket ON ticket_comments (ticket_id);

CREATE TABLE labels (
    id   TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL UNIQUE COLLATE NOCASE
);
CREATE TABLE ticket_labels (
    ticket_id TEXT NOT NULL REFERENCES tickets (id) ON DELETE CASCADE,
    label_id  TEXT NOT NULL REFERENCES labels (id) ON DELETE CASCADE,
    PRIMARY KEY (ticket_id, label_id)
);
CREATE INDEX ticket_labels_by_label ON ticket_labels (label_id);

CREATE TABLE spaces (
    id   TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL UNIQUE COLLATE NOCASE
);
CREATE TABLE ticket_spaces (
    ticket_id TEXT NOT NULL REFERENCES tickets (id) ON DELETE CASCADE,
    space_id  TEXT NOT NULL REFERENCES spaces (id) ON DELETE CASCADE,
    PRIMARY KEY (ticket_id, space_id)
);
CREATE INDEX ticket_spaces_by_space ON ticket_spaces (space_id);

-- Symmetric links (relates_to) are stored with the smaller id first.
CREATE TABLE ticket_links (
    id         TEXT PRIMARY KEY NOT NULL,
    type       TEXT NOT NULL,
    from_id    TEXT NOT NULL REFERENCES tickets (id) ON DELETE CASCADE,
    to_id      TEXT NOT NULL REFERENCES tickets (id) ON DELETE CASCADE,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    UNIQUE (type, from_id, to_id),
    CHECK (from_id <> to_id)
);
CREATE INDEX ticket_links_from ON ticket_links (from_id);
CREATE INDEX ticket_links_to ON ticket_links (to_id);

-- realm_id's '' default names no realm, so an insert without realm_id fails the foreign key.
CREATE TABLE backlog_lists (
    id         TEXT PRIMARY KEY NOT NULL,
    realm_id   TEXT NOT NULL DEFAULT '' REFERENCES realms (id) ON DELETE CASCADE,
    name       TEXT NOT NULL,
    position   INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
);
CREATE INDEX backlog_lists_by_realm ON backlog_lists (realm_id);

-- Where a task sits when its status is backlog. NULL list_id = the general Backlog; NULL position
-- sorts last. No row = general Backlog, position NULL.
CREATE TABLE backlog_entries (
    ticket_id TEXT PRIMARY KEY NOT NULL REFERENCES tickets (id) ON DELETE CASCADE,
    list_id   TEXT REFERENCES backlog_lists (id) ON DELETE SET NULL,
    position  INTEGER
);
CREATE INDEX backlog_entries_by_list ON backlog_entries (list_id);

-- A fresh install starts with the realm Life and four environments. Their UUIDv7 ids take the
-- current millisecond, one apart, so the environments sort in the order listed.
CREATE TEMP TABLE seed_ids AS
WITH RECURSIVE n (i) AS (SELECT 0 UNION ALL SELECT i + 1 FROM n WHERE i < 4),
now (ms) AS (SELECT CAST((julianday('now') - 2440587.5) * 86400000 AS INTEGER))
SELECT i, lower(printf('%08x-%04x-7%03x-%x%03x-%012x', (ms + i) >> 16, (ms + i) & 65535,
    random() & 4095, 8 + (random() & 3), random() & 4095, random() & 281474976710655)) AS id
FROM n, now;

INSERT INTO realms (id, prefix, name, color, position) SELECT id, 'LIFE', 'Life', 'lavender', 0 FROM seed_ids WHERE i = 0;
INSERT INTO key_sequences (realm, last_number) SELECT id, 0 FROM realms;
INSERT INTO environments (id, name, icon, color)
SELECT s.id, e.column2, e.column3, e.column4 FROM seed_ids s JOIN (VALUES
    (1, 'Home', 'House', 'orange'),
    (2, 'Computer', 'Laptop', 'blue'),
    (3, 'Phone', 'Phone', 'teal'),
    (4, 'Town', 'City', 'violet')
) e ON e.column1 = s.i;
DROP TABLE seed_ids;
