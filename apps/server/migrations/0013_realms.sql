-- 0013: realms. Every ticket and backlog list belongs to a realm, and keys become the realm's
-- prefix and a number from the realm's own sequence, such as LIFE-31. Existing tickets and lists
-- move to the realm Life (LIFE) and keep their ids and numbers: T-31 becomes LIFE-31. The shared
-- key sequence becomes Life's. db::migrate supplies Life's UUIDv7 in temp.realm_seed.
CREATE TEMP TABLE migration_check (ok INTEGER NOT NULL CONSTRAINT "0013 requires foreign keys off and a Rust realm id, with every ticket and number kept" CHECK (ok));
INSERT INTO migration_check SELECT NOT foreign_keys FROM pragma_foreign_keys;
CREATE TEMP TABLE IF NOT EXISTS realm_seed (id TEXT NOT NULL);
INSERT INTO migration_check SELECT count(*) = 1 AND min(id) GLOB '????????-????-7???-[89ab]???-????????????' FROM temp.realm_seed;

CREATE TEMP TABLE before_numbers AS SELECT id, number FROM tickets;
CREATE TEMP TABLE before_lists AS SELECT id FROM backlog_lists;

-- 1. Realms. Prefixes are 1 to 10 capital letters; G, T, R and P are the retired type prefixes,
-- so an old key such as T-31 can never name a ticket again.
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
INSERT INTO realms (id, prefix, name, color, position) SELECT id, 'LIFE', 'Life', 'lavender', 0 FROM temp.realm_seed;

-- 2. Tickets and backlog lists take a realm. The '' default only lets ALTER TABLE add the column
-- (foreign keys are off here); it names no realm, so an insert without realm_id fails the foreign
-- key. Drop it at the next rebuild of these tables.
ALTER TABLE tickets ADD COLUMN realm_id TEXT NOT NULL DEFAULT '' REFERENCES realms (id);
ALTER TABLE backlog_lists ADD COLUMN realm_id TEXT NOT NULL DEFAULT '' REFERENCES realms (id) ON DELETE CASCADE;
UPDATE tickets SET realm_id = (SELECT id FROM temp.realm_seed);
UPDATE backlog_lists SET realm_id = (SELECT id FROM temp.realm_seed);

-- 3. Life's sequence is the old shared one, at its high-water mark or the highest number, whichever
-- is higher. Numbers are unique per realm.
INSERT OR IGNORE INTO key_sequences (realm, last_number) VALUES ('', 0);
UPDATE key_sequences SET realm = (SELECT id FROM temp.realm_seed),
    last_number = max(last_number, (SELECT coalesce(max(number), 0) FROM tickets))
WHERE realm = '';
DROP INDEX tickets_number;
CREATE UNIQUE INDEX tickets_number ON tickets (realm_id, number);
CREATE INDEX backlog_lists_by_realm ON backlog_lists (realm_id);

-- Every new ticket takes the next number of its realm's sequence, whichever code path inserts
-- it. The server adds the sequence row when it creates a realm. A row inserted with a number
-- keeps it. Numbers are never handed out twice within a realm.
DROP TRIGGER tickets_number;
CREATE TRIGGER tickets_number AFTER INSERT ON tickets WHEN NEW.number IS NULL BEGIN
    UPDATE key_sequences SET last_number = last_number + 1 WHERE realm = NEW.realm_id;
    UPDATE tickets SET number = (SELECT last_number FROM key_sequences WHERE realm = NEW.realm_id) WHERE id = NEW.id;
END;

-- 4. Checks: a failure aborts the whole migration.
INSERT INTO migration_check SELECT (SELECT count(*) FROM before_numbers) = (SELECT count(*) FROM tickets);
INSERT INTO migration_check SELECT NOT EXISTS (
    SELECT 1 FROM before_numbers b LEFT JOIN tickets t ON t.id = b.id
    WHERE t.id IS NULL OR t.number IS NOT b.number);
INSERT INTO migration_check SELECT (SELECT count(*) FROM before_lists) = (SELECT count(*) FROM backlog_lists);
INSERT INTO migration_check SELECT NOT EXISTS (SELECT 1 FROM tickets WHERE realm_id <> (SELECT id FROM temp.realm_seed) OR number IS NULL);
INSERT INTO migration_check SELECT NOT EXISTS (SELECT 1 FROM backlog_lists WHERE realm_id <> (SELECT id FROM temp.realm_seed));
INSERT INTO migration_check SELECT count(*) = 1 FROM key_sequences;
INSERT INTO migration_check SELECT last_number >= (SELECT coalesce(max(number), 0) FROM tickets)
    FROM key_sequences WHERE realm = (SELECT id FROM temp.realm_seed);
INSERT INTO migration_check SELECT count(*) = 0 FROM pragma_foreign_key_check;

DROP TABLE migration_check;
DROP TABLE before_numbers;
DROP TABLE before_lists;
DROP TABLE realm_seed;
