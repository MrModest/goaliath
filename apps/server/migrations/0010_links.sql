-- Links between goals, projects and tasks, Jira-style ("blocks", "depends on", "relates to").
-- Each link is stored once: directed types in their canonical direction (from blocks to, from
-- depends on to), and symmetric ones with the smaller (kind, id) first. Neither type nor kind is
-- CHECKed: the valid ones live in links::TYPES and links::KINDS (and the web's linkTypes), so a
-- new type or kind needs no table rebuild.
CREATE TABLE links (
    id         INTEGER PRIMARY KEY,
    type       TEXT NOT NULL,
    from_kind  TEXT NOT NULL,
    from_id    INTEGER NOT NULL,
    to_kind    TEXT NOT NULL,
    to_id      INTEGER NOT NULL,
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    UNIQUE (type, from_kind, from_id, to_kind, to_id),
    CHECK (from_kind != to_kind OR from_id != to_id)
);
CREATE INDEX links_from ON links (from_kind, from_id);
CREATE INDEX links_to ON links (to_kind, to_id);

-- Ids are polymorphic, so no foreign keys: these triggers drop an item's links in both directions
-- when it is deleted. A migration that rebuilds goals, projects or tasks must recreate its trigger.
CREATE TRIGGER goals_links AFTER DELETE ON goals BEGIN
    DELETE FROM links WHERE (from_kind = 'goal' AND from_id = OLD.id) OR (to_kind = 'goal' AND to_id = OLD.id);
END;

CREATE TRIGGER projects_links AFTER DELETE ON projects BEGIN
    DELETE FROM links WHERE (from_kind = 'project' AND from_id = OLD.id) OR (to_kind = 'project' AND to_id = OLD.id);
END;

CREATE TRIGGER tasks_links AFTER DELETE ON tasks BEGIN
    DELETE FROM links WHERE (from_kind = 'task' AND from_id = OLD.id) OR (to_kind = 'task' AND to_id = OLD.id);
END;
