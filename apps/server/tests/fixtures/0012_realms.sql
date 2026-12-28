-- db::tests fixture: invented data at migration 0012 for migration 0013 (realms). Ids are
-- readable text; the schema only needs them unique.
PRAGMA foreign_keys = ON;
INSERT INTO backlog_lists (id, name, position, created_at) VALUES
 ('list-garden', 'Garden', 0, '2026-02-01T00:00:00Z'),
 ('list-empty', 'Someday', 1, '2026-02-02T00:00:00Z');
INSERT INTO tickets (id, type, number, name, description, status, parent_id, position, deadline, pinned, pinned_at, created_at, updated_at) VALUES
 ('goal-garden', 'goal', 1, 'Garden', 'see T-3', 'in_progress', NULL, 0, NULL, 1, '2026-02-03T00:00:00Z', '2026-02-01T00:00:00Z', '2026-02-01T00:00:00Z'),
 ('goal-sub', 'goal', 2, 'Vegetables', '', 'backlog', 'goal-garden', 0, NULL, 0, NULL, '2026-02-01T00:00:00Z', '2026-02-01T00:00:00Z'),
 ('task-beds', 'task', 3, 'Build the beds', '', 'in_progress', 'goal-sub', 1, '2026-04-01', 1, '2026-02-04T00:00:00Z', '2026-02-02T00:00:00Z', '2026-02-02T00:00:00Z'),
 ('task-wood', 'task', 4, 'Buy wood', '', 'backlog', 'task-beds', 0, NULL, 0, NULL, '2026-02-02T00:00:00Z', '2026-02-02T00:00:00Z'),
 ('routine-water', 'routine', 5, 'Water', '', 'building', 'goal-garden', 2, NULL, 1, '2026-02-05T00:00:00Z', '2026-02-02T00:00:00Z', '2026-02-02T00:00:00Z'),
 ('task-seeds', 'task', 7, 'Order seeds', '', 'backlog', NULL, 0, NULL, 0, NULL, '2026-02-03T00:00:00Z', '2026-02-03T00:00:00Z'),
 ('task-loose', 'task', 9, 'Loose task', '', 'done', NULL, 1, NULL, 0, NULL, '2026-02-03T00:00:00Z', '2026-02-03T00:00:00Z');
-- Numbers 6, 8, 10 and 11 were handed out to tickets that were deleted since: the sequence is
-- above the highest live number.
UPDATE key_sequences SET last_number = 11 WHERE realm = '';
INSERT INTO routine_schedules (ticket_id, weekdays, every_n_weeks, anchor_date, time) VALUES ('routine-water', 65, 1, '2026-02-02', '07:00');
INSERT INTO routine_ticks (id, ticket_id, date, value, ticked_at) VALUES ('tick-1', 'routine-water', '2026-02-03', 'success', '2026-02-03T07:00:00Z');
INSERT INTO steps (id, ticket_id, text, status, position, created_at, updated_at) VALUES
 ('step-measure', 'task-beds', 'Measure the yard', 'done', 0, '2026-02-02T00:00:00Z', '2026-02-02T00:00:00Z'),
 ('step-saw', 'task-wood', 'Find a saw', 'todo', 0, '2026-02-02T00:00:00Z', '2026-02-02T00:00:00Z');
INSERT INTO step_environments (step_id, environment_id) SELECT 'step-saw', id FROM environments ORDER BY id LIMIT 1;
INSERT INTO ticket_comments (id, ticket_id, body, created_at, updated_at) VALUES
 ('comment-beds', 'task-beds', 'Raised beds, see G-1', '2026-02-02T00:00:00Z', '2026-02-02T00:00:00Z');
INSERT INTO labels (id, name) VALUES ('label-outside', 'outside');
INSERT INTO ticket_labels (label_id, ticket_id) VALUES ('label-outside', 'task-beds');
INSERT INTO spaces (id, name) VALUES ('space-garden', 'garden');
INSERT INTO ticket_spaces (space_id, ticket_id) VALUES ('space-garden', 'goal-garden');
INSERT INTO ticket_links (id, type, from_id, to_id, created_at) VALUES
 ('link-1', 'blocks', 'task-wood', 'task-beds', '2026-02-04T00:00:00Z'),
 ('link-2', 'relates_to', 'goal-garden', 'task-seeds', '2026-02-04T00:00:00Z');
INSERT INTO backlog_entries (ticket_id, list_id, position) VALUES
 ('task-seeds', 'list-garden', 0), ('task-wood', NULL, 0);
