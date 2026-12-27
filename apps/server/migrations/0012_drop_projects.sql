-- 0012: projects become tasks. Each former project takes a new number from the key sequence, in
-- the order of its old number, so P-7 becomes a T- key above every number handed out so far. The
-- old number is retired: it stays below the sequence's high-water mark and is never reused.
-- Ids, parents, positions, backlog entries, links, comments, labels and spaces don't move.
CREATE TEMP TABLE migration_check (ok INTEGER NOT NULL CONSTRAINT "0012 must keep every ticket and never reuse a number" CHECK (ok));
CREATE TEMP TABLE before_counts AS SELECT count(*) AS n, coalesce(max(number), 0) AS high FROM tickets;

-- Rows inserted with an explicit number don't advance the sequence, so start above both.
CREATE TEMP TABLE project_numbers AS
SELECT id, (SELECT max(last_number, (SELECT high FROM before_counts)) FROM key_sequences WHERE realm = '')
    + row_number() OVER (ORDER BY number, id) AS number
FROM tickets WHERE type = 'project';

UPDATE key_sequences SET last_number = max(last_number, (SELECT high FROM before_counts))
    + (SELECT count(*) FROM project_numbers) WHERE realm = '';
UPDATE tickets SET type = 'task', number = (SELECT p.number FROM project_numbers p WHERE p.id = tickets.id)
WHERE type = 'project';

INSERT INTO migration_check SELECT NOT EXISTS (SELECT 1 FROM tickets WHERE type = 'project');
INSERT INTO migration_check SELECT (SELECT n FROM before_counts) = (SELECT count(*) FROM tickets);
INSERT INTO migration_check SELECT count(*) = 0 FROM tickets WHERE number IS NULL;
INSERT INTO migration_check SELECT last_number >= (SELECT coalesce(max(number), 0) FROM tickets) FROM key_sequences WHERE realm = '';
INSERT INTO migration_check SELECT count(*) = 0 FROM pragma_foreign_key_check;

DROP TABLE migration_check;
DROP TABLE before_counts;
DROP TABLE project_numbers;
