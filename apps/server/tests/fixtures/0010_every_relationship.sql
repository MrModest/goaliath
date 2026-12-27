-- db::tests fixture: invented data at migration 0010 that covers every relationship. Names and
-- texts carry the old id ("#n"), so the order can be checked after migration 0011.
PRAGMA foreign_keys = ON;
INSERT INTO backlog_lists (id, name, position, created_at) VALUES (1, 'list #1', 1, '2026-01-02T00:00:00Z'), (2, 'list #2', 0, '2026-01-02T00:00:00Z');
INSERT INTO goals (id, name, status, color, pinned, pinned_at, created_at, updated_at) VALUES
 (1, 'goal #1', 'in_progress', 'red', 0, NULL, '2026-01-01T10:00:00Z', '2026-01-02T10:00:00Z'),
 (2, 'goal #2', 'backlog', 'blue', 1, '2026-02-01T00:00:00Z', '2026-01-01T10:00:00Z', '2026-01-01T10:00:00Z');
INSERT INTO projects (id, name, description, status, parent_goal_id, parent_project_id, backlog_list_id, backlog_position, position, created_at) VALUES
 (1, 'project #1', 'see T-4', 'in_progress', 1, NULL, NULL, NULL, 0, '2026-01-03T00:00:00Z'),
 (2, 'project #2', '', 'backlog', NULL, 1, 1, 0, 1, '2026-01-03T00:00:00Z'),
 (3, 'project #3', '', 'backlog', NULL, NULL, NULL, 2, 0, '2026-01-02T00:00:00Z');
INSERT INTO tasks (id, name, status, parent_goal_id, parent_project_id, deadline, pinned, pinned_at, backlog_list_id, backlog_position, position, created_at) VALUES
 (1, 'task #1', 'todo', NULL, 1, '2026-03-01', 1, '2026-02-02T00:00:00Z', NULL, NULL, 0, '2026-01-04T00:00:00Z'),
 (2, 'task #2', 'backlog', NULL, 2, NULL, 0, NULL, 1, 1, 1, '2026-01-04T00:00:00Z'),
 (3, 'task #3', 'done', 1, NULL, NULL, 0, NULL, 2, NULL, 2, '2026-01-04T00:00:00Z'),
 (4, 'task #4', 'backlog', NULL, NULL, NULL, 0, NULL, NULL, 0, 0, '2025-12-01T00:00:00Z'), -- created_at goes backwards
 (5, 'task #5', 'todo', NULL, NULL, NULL, 0, NULL, NULL, NULL, 0, '2026-01-05T00:00:00Z');
DELETE FROM tasks WHERE id = 5;  -- number 11 is never reused; rowid 5 is
INSERT INTO tasks (id, name, status, created_at) VALUES (5, 'task #5 reused rowid', 'in_progress', '2026-01-06T00:00:00Z');
INSERT INTO routines (id, name, status, parent_goal_id, parent_project_id, weekdays, every_n_weeks, anchor_date, time, pinned, pinned_at, position, created_at) VALUES
 (1, 'routine #1', 'building', 1, NULL, 127, 1, '2026-01-01', '07:30', 0, NULL, 3, '2026-01-07T00:00:00Z'),
 (2, 'routine #2', 'draft', NULL, 1, 21, 2, '2026-01-05', NULL, 1, '2026-02-03T00:00:00Z', 2, '2026-01-06T00:00:00Z'),
 (3, 'routine #3', 'paused', 2, NULL, 64, 1, '2026-01-05', NULL, 0, NULL, 0, '2026-01-06T00:00:00Z');
INSERT INTO routine_ticks (routine_id, date, value, ticked_at) VALUES
 (1, '2026-01-08', 'success', '2026-01-08T07:31:00Z'), (1, '2026-01-09', 'fail', '2026-01-10T00:00:00Z'),
 (2, '2026-01-08', 'success', '2026-01-08T09:00:00Z');
INSERT INTO steps (id, task_id, text, status, due, position, pinned, pinned_at, created_at) VALUES
 (1, 1, 'step #1', 'done', NULL, 1, 0, NULL, '2026-01-04T00:00:01Z'),
 (2, 1, 'step #2', 'todo', '2026-02-10', 0, 1, '2026-02-04T00:00:00Z', '2026-01-04T00:00:01Z'),
 (3, 1, 'step #3', 'wip', NULL, 2, 0, NULL, '2026-01-04T00:00:01Z'),
 (4, 2, 'step #4', 'skip', NULL, 0, 0, NULL, '2026-01-04T00:00:00Z'),
 (5, 5, 'step #5', 'todo', NULL, 0, 0, NULL, '2026-01-03T00:00:00Z');  -- older than step 4
INSERT INTO step_environments (step_id, environment_id) VALUES (1, 1), (1, 2), (2, 3), (4, 4);
INSERT INTO comments (id, goal_id, project_id, task_id, routine_id, body, created_at) VALUES
 (1, NULL, NULL, 1, NULL, 'comment #1 on task', '2026-01-05T00:00:00Z'),
 (2, NULL, NULL, 1, NULL, 'comment #2 on task same second', '2026-01-05T00:00:00Z'),
 (3, NULL, NULL, NULL, 1, 'comment #3 on routine', '2026-01-08T00:00:00Z'),
 (4, 1, NULL, NULL, NULL, 'comment #4 on goal', '2026-01-08T00:00:00Z'),
 (5, NULL, 2, NULL, NULL, 'comment #5 on project', '2026-01-08T00:00:00Z'),
 (6, NULL, NULL, NULL, 2, 'comment #6 on draft routine', '2026-01-01T00:00:00Z');
INSERT INTO labels (id, name) VALUES (1, 'label #1'), (2, 'Label #2');
INSERT INTO item_labels (label_id, goal_id, project_id, task_id) VALUES (1, 1, NULL, NULL), (1, NULL, NULL, 1), (2, NULL, 2, NULL), (2, NULL, NULL, 1);
INSERT INTO spaces (id, name) VALUES (1, 'space #1'), (2, 'space #2');
INSERT INTO item_spaces (space_id, goal_id, project_id, task_id) VALUES (1, 2, NULL, NULL), (2, NULL, 1, NULL), (1, NULL, NULL, 4);
INSERT INTO links (id, type, from_kind, from_id, to_kind, to_id, created_at) VALUES
 (1, 'blocks', 'task', 1, 'task', 2, '2026-01-09T00:00:00Z'),
 (2, 'relates_to', 'project', 1, 'task', 1, '2026-01-09T00:00:00Z'),
 (3, 'relates_to', 'task', 3, 'goal', 1, '2026-01-09T00:00:00Z'),
 (4, 'depends_on', 'project', 3, 'project', 2, '2026-01-09T00:00:00Z');
INSERT INTO meta (key, value) VALUES ('fixture', 'yes');
