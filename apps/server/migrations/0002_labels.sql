-- Labels: free-form tags on goals, projects and tasks (Jira-style).
-- name is unique case-insensitively and keeps the casing it was first created with.
-- A label without links is unused: suggestions skip it and writes delete it.
CREATE TABLE labels (
    id   INTEGER PRIMARY KEY,
    name TEXT NOT NULL UNIQUE COLLATE NOCASE
);

-- Exactly one owner, like comments. Deleting the owner or the label removes the link.
CREATE TABLE item_labels (
    label_id   INTEGER NOT NULL REFERENCES labels (id) ON DELETE CASCADE,
    goal_id    INTEGER REFERENCES goals (id) ON DELETE CASCADE,
    project_id INTEGER REFERENCES projects (id) ON DELETE CASCADE,
    task_id    INTEGER REFERENCES tasks (id) ON DELETE CASCADE,
    CHECK ((goal_id IS NOT NULL) + (project_id IS NOT NULL) + (task_id IS NOT NULL) = 1)
);

CREATE UNIQUE INDEX item_labels_goal ON item_labels (goal_id, label_id) WHERE goal_id IS NOT NULL;
CREATE UNIQUE INDEX item_labels_project ON item_labels (project_id, label_id) WHERE project_id IS NOT NULL;
CREATE UNIQUE INDEX item_labels_task ON item_labels (task_id, label_id) WHERE task_id IS NOT NULL;
CREATE INDEX item_labels_by_label ON item_labels (label_id);
