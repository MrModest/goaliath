-- Manual order of a goal's or project's direct children. Projects, tasks and routines under one
-- parent share a single position space. Tasks without a parent ignore it (the Backlog uses
-- backlog_position).
ALTER TABLE projects ADD COLUMN position INTEGER NOT NULL DEFAULT 0;
ALTER TABLE tasks ADD COLUMN position INTEGER NOT NULL DEFAULT 0;
ALTER TABLE routines ADD COLUMN position INTEGER NOT NULL DEFAULT 0;

-- Backfill from the previous display order: projects, then tasks, then routines, each by id.
CREATE TEMP TABLE child_rank AS
SELECT kind, id, row_number() OVER (
    PARTITION BY parent_goal_id, parent_project_id ORDER BY kind, id
) - 1 AS position
FROM (
    SELECT 0 AS kind, id, parent_goal_id, parent_project_id FROM projects
    UNION ALL
    SELECT 1, id, parent_goal_id, parent_project_id FROM tasks
    WHERE parent_goal_id IS NOT NULL OR parent_project_id IS NOT NULL
    UNION ALL
    SELECT 2, id, parent_goal_id, parent_project_id FROM routines
);

UPDATE projects SET position = (SELECT position FROM child_rank WHERE kind = 0 AND child_rank.id = projects.id);
UPDATE tasks SET position = coalesce((SELECT position FROM child_rank WHERE kind = 1 AND child_rank.id = tasks.id), 0);
UPDATE routines SET position = (SELECT position FROM child_rank WHERE kind = 2 AND child_rank.id = routines.id);

DROP TABLE child_rank;
