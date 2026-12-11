-- Spaces: free-form scopes on goals, projects and tasks, built like labels (0002).
-- An item's effective spaces are its own plus every ancestor's; the app derives them.
-- name is unique case-insensitively and keeps the casing it was first created with.
-- A space without links is unused: suggestions skip it and writes delete it.
CREATE TABLE spaces (
    id   INTEGER PRIMARY KEY,
    name TEXT NOT NULL UNIQUE COLLATE NOCASE
);

-- Exactly one owner. Deleting the owner or the space removes the link.
CREATE TABLE item_spaces (
    space_id   INTEGER NOT NULL REFERENCES spaces (id) ON DELETE CASCADE,
    goal_id    INTEGER REFERENCES goals (id) ON DELETE CASCADE,
    project_id INTEGER REFERENCES projects (id) ON DELETE CASCADE,
    task_id    INTEGER REFERENCES tasks (id) ON DELETE CASCADE,
    CHECK ((goal_id IS NOT NULL) + (project_id IS NOT NULL) + (task_id IS NOT NULL) = 1)
);

CREATE UNIQUE INDEX item_spaces_goal ON item_spaces (goal_id, space_id) WHERE goal_id IS NOT NULL;
CREATE UNIQUE INDEX item_spaces_project ON item_spaces (project_id, space_id) WHERE project_id IS NOT NULL;
CREATE UNIQUE INDEX item_spaces_task ON item_spaces (task_id, space_id) WHERE task_id IS NOT NULL;
CREATE INDEX item_spaces_by_space ON item_spaces (space_id);
