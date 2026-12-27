-- db::tests fixture: invented data at migration 0011 with projects in every relationship, for
-- migration 0012. Ids are readable text; the schema only needs them unique.
PRAGMA foreign_keys = ON;
INSERT INTO backlog_lists (id, name, position, created_at) VALUES ('list-spring', 'Spring', 0, '2026-01-02T00:00:00Z');
INSERT INTO tickets (id, type, number, name, description, status, parent_id, position, deadline, pinned, pinned_at, created_at, updated_at) VALUES
 ('goal-homelab', 'goal', 1, 'Homelab', '', 'in_progress', NULL, 0, NULL, 0, NULL, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z'),
 ('project-proxy', 'project', 2, 'Proxy', 'see P-3', 'in_progress', 'goal-homelab', 1, NULL, 1, '2026-01-05T00:00:00Z', '2026-01-02T00:00:00Z', '2026-01-03T00:00:00Z'),
 ('project-certs', 'project', 3, 'Certificates', '', 'todo', 'project-proxy', 0, NULL, 0, NULL, '2026-01-02T00:00:00Z', '2026-01-02T00:00:00Z'),
 ('task-renew', 'task', 4, 'Renew the certificate', '', 'todo', 'project-certs', 0, '2026-03-01', 0, NULL, '2026-01-03T00:00:00Z', '2026-01-03T00:00:00Z'),
 ('task-ports', 'task', 5, 'Open the ports', '', 'done', 'project-proxy', 2, NULL, 0, NULL, '2026-01-03T00:00:00Z', '2026-01-04T00:00:00Z'),
 ('routine-logs', 'routine', 6, 'Check the logs', '', 'building', 'project-proxy', 3, NULL, 1, '2026-01-06T00:00:00Z', '2026-01-03T00:00:00Z', '2026-01-03T00:00:00Z'),
 ('project-spring', 'project', 7, 'Spring cleaning', '', 'backlog', NULL, 0, NULL, 0, NULL, '2026-01-04T00:00:00Z', '2026-01-04T00:00:00Z'),
 ('task-windows', 'task', 8, 'Wash the windows', '', 'backlog', 'project-spring', 0, NULL, 0, NULL, '2026-01-04T00:00:00Z', '2026-01-04T00:00:00Z'),
 ('project-garage', 'project', 9, 'Garage', '', 'backlog', NULL, 1, NULL, 0, NULL, '2026-01-05T00:00:00Z', '2026-01-05T00:00:00Z'),
 ('task-loose', 'task', 10, 'Loose task', '', 'backlog', NULL, 2, NULL, 0, NULL, '2026-01-05T00:00:00Z', '2026-01-05T00:00:00Z');
-- Numbers 11 and 12 were handed out to tickets that were deleted since.
UPDATE key_sequences SET last_number = 12 WHERE realm = '';
INSERT INTO routine_schedules (ticket_id, weekdays, every_n_weeks, anchor_date, time) VALUES ('routine-logs', 127, 1, '2026-01-01', '08:00');
INSERT INTO steps (id, ticket_id, text, status, position, created_at, updated_at) VALUES
 ('step-order', 'task-renew', 'Order the certificate', 'done', 0, '2026-01-03T00:00:00Z', '2026-01-03T00:00:00Z'),
 ('step-install', 'task-renew', 'Install it', 'todo', 1, '2026-01-03T00:00:00Z', '2026-01-03T00:00:00Z'),
 ('step-buckets', 'task-windows', 'Find the buckets', 'todo', 0, '2026-01-04T00:00:00Z', '2026-01-04T00:00:00Z');
INSERT INTO ticket_comments (id, ticket_id, body, created_at, updated_at) VALUES
 ('comment-proxy', 'project-proxy', 'Caddy or nginx?', '2026-01-03T00:00:00Z', '2026-01-03T00:00:00Z'),
 ('comment-renew', 'task-renew', 'Due in March', '2026-01-03T00:00:00Z', '2026-01-03T00:00:00Z');
INSERT INTO labels (id, name) VALUES ('label-infra', 'infra');
INSERT INTO ticket_labels (label_id, ticket_id) VALUES ('label-infra', 'project-proxy'), ('label-infra', 'task-renew');
INSERT INTO spaces (id, name) VALUES ('space-homelab', 'homelab'), ('space-house', 'household');
INSERT INTO ticket_spaces (space_id, ticket_id) VALUES ('space-homelab', 'project-certs'), ('space-house', 'project-spring');
INSERT INTO ticket_links (id, type, from_id, to_id, created_at) VALUES
 ('link-1', 'blocks', 'project-certs', 'task-ports', '2026-01-06T00:00:00Z'),
 ('link-2', 'relates_to', 'goal-homelab', 'project-spring', '2026-01-06T00:00:00Z'),
 ('link-3', 'depends_on', 'task-renew', 'project-proxy', '2026-01-06T00:00:00Z');
INSERT INTO backlog_entries (ticket_id, list_id, position) VALUES
 ('project-spring', 'list-spring', 0), ('task-windows', 'list-spring', 1),
 ('project-garage', NULL, 0), ('task-loose', NULL, 1);
