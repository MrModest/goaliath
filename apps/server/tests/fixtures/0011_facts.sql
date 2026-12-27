-- db::tests facts at migration 0011, in the same form as 0010_facts.sql.
CREATE TEMP TABLE k AS
SELECT type AS kind, id, CASE type WHEN 'goal' THEN 'G' WHEN 'project' THEN 'P' WHEN 'task' THEN 'T' ELSE 'R' END || '-' || number AS key FROM tickets;
SELECT 'count', type, count(*) FROM tickets GROUP BY type ORDER BY type;
SELECT 'ticket', k.key, t.type, row_number() OVER (PARTITION BY t.type ORDER BY t.id), quote(t.name), quote(t.description), t.status, pk.key, t.position, t.deadline, t.pinned, t.pinned_at, t.created_at, t.updated_at
FROM tickets t JOIN k ON k.id = t.id LEFT JOIN k pk ON pk.id = t.parent_id ORDER BY k.key;
SELECT 'schedule', k.key, weekdays, every_n_weeks, anchor_date, time FROM routine_schedules r JOIN k ON k.id = r.ticket_id ORDER BY k.key;
SELECT 'tick', k.key, date, value, ticked_at FROM routine_ticks x JOIN k ON k.id = x.ticket_id ORDER BY k.key, date;
SELECT 'step', k.key, row_number() OVER (PARTITION BY s.ticket_id ORDER BY s.position, s.id), quote(text), status, due, pinned, pinned_at, created_at, updated_at,
    (SELECT group_concat(name, ',') FROM (SELECT e.name FROM step_environments se JOIN environments e ON e.id = se.environment_id WHERE se.step_id = s.id ORDER BY e.id))
FROM steps s JOIN k ON k.id = s.ticket_id ORDER BY k.key, 3;
SELECT 'comment', k.key, row_number() OVER (PARTITION BY k.key ORDER BY c.created_at DESC, c.id DESC), quote(body), created_at, updated_at
FROM ticket_comments c JOIN k ON k.id = c.ticket_id ORDER BY k.key, 3;
SELECT 'label', k.key, l.name FROM ticket_labels x JOIN labels l ON l.id = x.label_id JOIN k ON k.id = x.ticket_id ORDER BY 2, 3;
SELECT 'space', k.key, s.name FROM ticket_spaces x JOIN spaces s ON s.id = x.space_id JOIN k ON k.id = x.ticket_id ORDER BY 2, 3;
SELECT 'link', row_number() OVER (ORDER BY l.id), l.type, CASE WHEN l.type = 'relates_to' THEN min(f.key, t.key) ELSE f.key END, CASE WHEN l.type = 'relates_to' THEN max(f.key, t.key) ELSE t.key END, l.created_at
FROM ticket_links l LEFT JOIN k f ON f.id = l.from_id LEFT JOIN k t ON t.id = l.to_id ORDER BY 3, 4, 5;
SELECT 'backlog', k.key, b.name, x.position FROM backlog_entries x JOIN k ON k.id = x.ticket_id LEFT JOIN backlog_lists b ON b.id = x.list_id ORDER BY 2;
SELECT 'backlog_list', row_number() OVER (ORDER BY position, id), name, position, created_at FROM backlog_lists ORDER BY 2;
SELECT 'environment', row_number() OVER (ORDER BY id), name, icon, color FROM environments ORDER BY 2;
SELECT 'label_name', name FROM labels ORDER BY name;
SELECT 'space_name', name FROM spaces ORDER BY name;
SELECT 'meta', key, value FROM meta ORDER BY key;
SELECT 'next_number', last_number + 1 FROM key_sequences WHERE realm = '';
DROP TABLE temp.k;
