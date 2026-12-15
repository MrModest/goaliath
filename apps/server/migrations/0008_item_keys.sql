-- Human-readable keys such as G-1, P-2, T-3. Goals, projects and tasks share one number sequence,
-- and only the number is stored; the app derives the prefix from the type. The number stays with
-- the item, so a future type conversion keeps it.
-- item_numbers is the counter: AUTOINCREMENT never hands out a number twice, even after the item
-- holding it is deleted. Each row is one number ever allocated.
CREATE TABLE item_numbers (number INTEGER PRIMARY KEY AUTOINCREMENT);

ALTER TABLE goals ADD COLUMN number INTEGER;
ALTER TABLE projects ADD COLUMN number INTEGER;
ALTER TABLE tasks ADD COLUMN number INTEGER;

-- Backfill in creation order across all three tables; ties go goals, projects, tasks, then id.
CREATE TEMP TABLE item_rank AS
SELECT kind, id, row_number() OVER (ORDER BY created_at, kind, id) AS number
FROM (
    SELECT 0 AS kind, id, created_at FROM goals
    UNION ALL
    SELECT 1, id, created_at FROM projects
    UNION ALL
    SELECT 2, id, created_at FROM tasks
);

UPDATE goals SET number = (SELECT number FROM item_rank WHERE kind = 0 AND item_rank.id = goals.id);
UPDATE projects SET number = (SELECT number FROM item_rank WHERE kind = 1 AND item_rank.id = projects.id);
UPDATE tasks SET number = (SELECT number FROM item_rank WHERE kind = 2 AND item_rank.id = tasks.id);

-- Moves the counter past the backfilled maximum.
INSERT INTO item_numbers (number) SELECT number FROM item_rank;
DROP TABLE item_rank;

CREATE UNIQUE INDEX goals_number ON goals (number);
CREATE UNIQUE INDEX projects_number ON projects (number);
CREATE UNIQUE INDEX tasks_number ON tasks (number);

-- Every new goal, project and task takes the next number, whichever code path inserts it. A row
-- inserted with a number keeps it. A migration that rebuilds one of these tables must recreate its
-- trigger.
CREATE TRIGGER goals_number AFTER INSERT ON goals WHEN NEW.number IS NULL BEGIN
    INSERT INTO item_numbers (number) VALUES (NULL);
    UPDATE goals SET number = last_insert_rowid() WHERE id = NEW.id;
END;

CREATE TRIGGER projects_number AFTER INSERT ON projects WHEN NEW.number IS NULL BEGIN
    INSERT INTO item_numbers (number) VALUES (NULL);
    UPDATE projects SET number = last_insert_rowid() WHERE id = NEW.id;
END;

CREATE TRIGGER tasks_number AFTER INSERT ON tasks WHEN NEW.number IS NULL BEGIN
    INSERT INTO item_numbers (number) VALUES (NULL);
    UPDATE tasks SET number = last_insert_rowid() WHERE id = NEW.id;
END;
