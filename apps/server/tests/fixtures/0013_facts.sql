-- db::tests facts around migration 0013, keyed by id, which the migration keeps.
SELECT 'ticket', id, type, number, name, description, status, parent_id, position, deadline, pinned, pinned_at, created_at, updated_at FROM tickets ORDER BY id;
SELECT 'schedule', ticket_id, weekdays, every_n_weeks, anchor_date, time FROM routine_schedules ORDER BY ticket_id;
SELECT 'tick', id, ticket_id, date, value, ticked_at FROM routine_ticks ORDER BY id;
SELECT 'step', id, ticket_id, text, status, due, position, pinned, pinned_at, created_at, updated_at FROM steps ORDER BY id;
SELECT 'step_environment', step_id, count(*) FROM step_environments GROUP BY step_id ORDER BY step_id;
SELECT 'comment', id, ticket_id, body, created_at, updated_at FROM ticket_comments ORDER BY id;
SELECT 'label', ticket_id, label_id FROM ticket_labels ORDER BY 2, 3;
SELECT 'space', ticket_id, space_id FROM ticket_spaces ORDER BY 2, 3;
SELECT 'link', id, type, from_id, to_id, created_at FROM ticket_links ORDER BY id;
SELECT 'backlog', ticket_id, list_id, position FROM backlog_entries ORDER BY ticket_id;
SELECT 'backlog_list', id, name, position, created_at FROM backlog_lists ORDER BY id;
