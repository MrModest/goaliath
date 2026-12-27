-- db::tests facts at migration 0010: one row per fact, keyed by ticket key, so they compare with
-- 0011_facts.sql. Expected difference: goal_color rows go and routines in draft show backlog.
CREATE TEMP TABLE k AS
SELECT 'goal' AS kind, id, 'G-' || number AS key FROM goals
UNION ALL SELECT 'project', id, 'P-' || number FROM projects
UNION ALL SELECT 'task', id, 'T-' || number FROM tasks
UNION ALL SELECT 'routine', id, 'R-' || (max(
        coalesce((SELECT seq FROM sqlite_sequence WHERE name = 'item_numbers'), 0),
        coalesce((SELECT max(number) FROM (SELECT number FROM goals UNION ALL SELECT number FROM projects UNION ALL SELECT number FROM tasks)), 0))
    + row_number() OVER (ORDER BY created_at, id)) FROM routines;
CREATE TEMP TABLE t AS
SELECT 'goal' AS kind, id, name, description, status, NULL AS pk, NULL AS pid, 0 AS position, NULL AS deadline, pinned, pinned_at, created_at, updated_at FROM goals
UNION ALL SELECT 'project', id, name, description, status, CASE WHEN parent_goal_id IS NOT NULL THEN 'goal' WHEN parent_project_id IS NOT NULL THEN 'project' END, coalesce(parent_goal_id, parent_project_id), position, NULL, pinned, pinned_at, created_at, updated_at FROM projects
UNION ALL SELECT 'task', id, name, description, status, CASE WHEN parent_goal_id IS NOT NULL THEN 'goal' WHEN parent_project_id IS NOT NULL THEN 'project' END, coalesce(parent_goal_id, parent_project_id), position, deadline, pinned, pinned_at, created_at, updated_at FROM tasks
UNION ALL SELECT 'routine', id, name, description, status, CASE WHEN parent_goal_id IS NOT NULL THEN 'goal' ELSE 'project' END, coalesce(parent_goal_id, parent_project_id), position, NULL, pinned, pinned_at, created_at, updated_at FROM routines;
SELECT 'count', kind, count(*) FROM t GROUP BY kind ORDER BY kind;
SELECT 'ticket', k.key, t.kind, row_number() OVER (PARTITION BY t.kind ORDER BY t.id), quote(t.name), quote(t.description), t.status, pk.key, t.position, t.deadline, t.pinned, t.pinned_at, t.created_at, t.updated_at
FROM t JOIN k ON k.kind = t.kind AND k.id = t.id LEFT JOIN k pk ON pk.kind = t.pk AND pk.id = t.pid ORDER BY k.key;
SELECT 'goal_color', k.key, g.color FROM goals g JOIN k ON k.kind = 'goal' AND k.id = g.id ORDER BY k.key;
SELECT 'schedule', k.key, weekdays, every_n_weeks, anchor_date, time FROM routines r JOIN k ON k.kind = 'routine' AND k.id = r.id ORDER BY k.key;
SELECT 'tick', k.key, date, value, ticked_at FROM routine_ticks x JOIN k ON k.kind = 'routine' AND k.id = x.routine_id ORDER BY k.key, date;
SELECT 'step', k.key, row_number() OVER (PARTITION BY s.task_id ORDER BY s.position, s.id), quote(text), status, due, pinned, pinned_at, created_at, updated_at,
    (SELECT group_concat(name, ',') FROM (SELECT e.name FROM step_environments se JOIN environments e ON e.id = se.environment_id WHERE se.step_id = s.id ORDER BY e.id))
FROM steps s JOIN k ON k.kind = 'task' AND k.id = s.task_id ORDER BY k.key, 3;
SELECT 'comment', k.key, row_number() OVER (PARTITION BY k.key ORDER BY c.created_at DESC, c.id DESC), quote(body), created_at, updated_at
FROM comments c JOIN k ON (k.kind, k.id) IN (VALUES ('goal', c.goal_id), ('project', c.project_id), ('task', c.task_id), ('routine', c.routine_id)) ORDER BY k.key, 3;
SELECT 'label', k.key, l.name FROM item_labels x JOIN labels l ON l.id = x.label_id JOIN k ON (k.kind, k.id) IN (VALUES ('goal', x.goal_id), ('project', x.project_id), ('task', x.task_id)) ORDER BY 2, 3;
SELECT 'space', k.key, s.name FROM item_spaces x JOIN spaces s ON s.id = x.space_id JOIN k ON (k.kind, k.id) IN (VALUES ('goal', x.goal_id), ('project', x.project_id), ('task', x.task_id)) ORDER BY 2, 3;
SELECT 'link', row_number() OVER (ORDER BY l.id), l.type, CASE WHEN l.type = 'relates_to' THEN min(f.key, t.key) ELSE f.key END, CASE WHEN l.type = 'relates_to' THEN max(f.key, t.key) ELSE t.key END, l.created_at
FROM links l LEFT JOIN k f ON f.kind = l.from_kind AND f.id = l.from_id LEFT JOIN k t ON t.kind = l.to_kind AND t.id = l.to_id ORDER BY 3, 4, 5;
SELECT 'backlog', k.key, b.name, x.backlog_position FROM (
    SELECT 'project' AS kind, id, backlog_list_id, backlog_position FROM projects UNION ALL SELECT 'task', id, backlog_list_id, backlog_position FROM tasks
) x JOIN k ON k.kind = x.kind AND k.id = x.id LEFT JOIN backlog_lists b ON b.id = x.backlog_list_id
WHERE x.backlog_list_id IS NOT NULL OR x.backlog_position IS NOT NULL ORDER BY 2;
SELECT 'backlog_list', row_number() OVER (ORDER BY position, id), name, position, created_at FROM backlog_lists ORDER BY 2;
SELECT 'environment', row_number() OVER (ORDER BY id), name, icon, color FROM environments ORDER BY 2;
SELECT 'label_name', name FROM labels ORDER BY name;
SELECT 'space_name', name FROM spaces ORDER BY name;
SELECT 'meta', key, value FROM meta ORDER BY key;
SELECT 'next_number', max(coalesce((SELECT seq FROM sqlite_sequence WHERE name = 'item_numbers'), 0),
    coalesce((SELECT max(number) FROM (SELECT number FROM goals UNION ALL SELECT number FROM projects UNION ALL SELECT number FROM tasks)), 0)) + (SELECT count(*) FROM routines) + 1;
DROP TABLE temp.k;
DROP TABLE temp.t;
