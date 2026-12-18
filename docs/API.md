# Goaliath API contract

The source of truth for the server (`apps/server`) and the web app (`apps/web`). `docs/SPEC.md` describes the product, and this file defines the wire format and the derived logic. The schema lives in `apps/server/migrations/`.

## Conventions

- REST endpoints are under `/api`. Requests and responses use JSON with `snake_case` keys. There is no auth.
- Paths below use `:id` for readability. In Axum 0.8, write them as `{id}`.
- **Dates** are `"YYYY-MM-DD"` strings. **Timestamps** are RFC3339 UTC strings with second precision (`"2026-12-07T09:12:00Z"`). The frontend formats timestamps in the browser's local time.
- **Today** is the server's local date (`chrono::Local::now().date_naive()`, driven by the `TZ` env var). Every page response that needs it includes `today`, and the frontend must use that value, not the browser's clock, for "overdue", "today", "Tue 8" and similar labels.
- **Create** (`POST`) returns the created entity with `201`. **Update** (`PATCH`) returns the updated entity with `200`. A successful **Delete** returns `204`.
- **PATCH semantics**: an absent key leaves the field unchanged, and `null` clears a nullable field. (In Rust, use `Option<Option<T>>` with `#[serde(default, with = "::serde_with::rust::double_option")]` or an equivalent.)
- **Pinning**: send `pinned: true|false`. The server sets `pinned_at = now` when the value goes from false to true and sets it to `null` when it goes to false. Clients never send `pinned_at`. Pinning a task whose status is `backlog` also sets its status to `todo`; unpinning leaves the status alone.
- `updated_at` is bumped by the server on every PATCH of that row.
- **Parent** is written and read as `ParentRef = {kind: "goal" | "project", id}`, or `null` for a project or task without a parent (routines always have one). The server validates that the parent exists and rejects a project becoming its own ancestor (`400`).
- **Errors** use the HTTP status code (`400` for validation, `404` for unknown ids, `500` for server failures) and the body `{"error": "human readable message"}`. Missing or mistyped inputs report the field, for example `name is required` or `parent.id must be an integer`. Invalid enum values include the allowed values for that item kind. Unknown IDs report the singular kind and ID, for example `task 99999 not found`.
- **Names, step text and comment bodies** are trimmed on write. Empty values return `name must not be empty`, `text must not be empty` or `body must not be empty`.
- **Parsing** of `@env` and `today` / `tomorrow` / weekday names in step input happens only in the frontend. The API takes structured fields.

## Types

Copy this block verbatim into `apps/web/src/lib/api-types.ts`.

```ts
// ---------- primitives ----------
export type Id = number;
export type DateStr = string;      // "YYYY-MM-DD"
export type Timestamp = string;    // RFC3339 UTC, "2026-12-07T09:12:00Z"

export type GoalStatus = 'backlog' | 'formalized' | 'in_progress' | 'paused' | 'blocked' | 'done' | 'cancelled';
export type ProjectStatus = 'backlog' | 'todo' | 'in_progress' | 'paused' | 'blocked' | 'done' | 'cancelled';
export type TaskStatus = 'backlog' | 'todo' | 'in_progress' | 'paused' | 'blocked' | 'done' | 'cancelled';
export type StepStatus = 'todo' | 'wip' | 'done' | 'skip';
export type RoutineStatus = 'draft' | 'paused' | 'building' | 'accomplished' | 'failed';
export type GoalColor = 'red' | 'orange' | 'yellow' | 'green' | 'teal' | 'blue' | 'violet' | 'pink';

/** Stored tick values. */
export type TickValue = 'success' | 'fail' | 'skip';
export type EffectiveTick = TickValue | 'pending' | 'future';

/** ISO weekday: 1 = Mon ... 7 = Sun. */
export type Weekday = 1 | 2 | 3 | 4 | 5 | 6 | 7;

export type CommentableKind = 'goals' | 'projects' | 'tasks' | 'routines';

export interface ParentRef { kind: 'goal' | 'project'; id: Id }

/** Human-readable key of a goal, project or task, such as "G-1", "P-2" or "T-3" (see Item keys). */
export type ItemKey = string;

/** Ancestors only, root goal first, the item itself excluded. `color` is set only on goal crumbs. */
export interface Crumb { kind: 'goal' | 'project'; id: Id; key: ItemKey; name: string; color?: GoalColor }
export type Breadcrumb = Crumb[];

export interface Progress { done: number; total: number }

export interface ApiError { error: string }

// ---------- entities (returned by create / update) ----------
export interface Goal {
  id: Id; key: ItemKey; name: string; description: string; status: GoalStatus; color: GoalColor; labels: string[]; spaces: string[];
  pinned: boolean; pinned_at: Timestamp | null; created_at: Timestamp; updated_at: Timestamp;
}
export interface Project {
  id: Id; key: ItemKey; name: string; description: string; status: ProjectStatus; parent: ParentRef | null; labels: string[]; spaces: string[];
  pinned: boolean; pinned_at: Timestamp | null; created_at: Timestamp; updated_at: Timestamp;
}
export interface Task {
  id: Id; key: ItemKey; name: string; description: string; status: TaskStatus; parent: ParentRef | null;
  deadline: DateStr | null; labels: string[]; spaces: string[];
  pinned: boolean; pinned_at: Timestamp | null; created_at: Timestamp; updated_at: Timestamp;
}
export interface Step {
  id: Id; task_id: Id; text: string; status: StepStatus; due: DateStr | null;
  environment_ids: Id[]; position: number;
  pinned: boolean; pinned_at: Timestamp | null; created_at: Timestamp; updated_at: Timestamp;
}
export interface Routine {
  id: Id; name: string; description: string; status: RoutineStatus; parent: ParentRef;
  weekdays: Weekday[];          // sorted ascending
  every_n_weeks: number;        // >= 1
  anchor_date: DateStr;
  time: string | null;          // "HH:MM", display only
  pinned: boolean; pinned_at: Timestamp | null; created_at: Timestamp; updated_at: Timestamp;
}
export interface Comment { id: Id; body: string; created_at: Timestamp; updated_at: Timestamp }
export type EnvironmentColor = 'orange' | 'blue' | 'teal' | 'violet' | 'slate' | 'amber' | 'rose' | 'green';
export interface Environment { id: Id; name: string; icon: string | null; color: EnvironmentColor | null }
export interface BacklogList { id: Id; name: string; position: number }

/** A stored routine tick. Lists hold only these: a missing past date is skip, and today without one is pending when `scheduled_today`. */
export interface TickRecord { date: DateStr; value: 'success' | 'fail'; ticked_at: Timestamp }
/** The effective value of one day, as returned by the tick endpoints. `ticked_at` is null without a stored tick. */
export interface DayTick { date: DateStr; value: EffectiveTick; ticked_at: Timestamp | null }

// ---------- request bodies ----------
/** `labels` and `spaces` (own spaces) replace the whole set (see Labels and Spaces below). */
export interface CreateGoal { name: string; description?: string; status?: GoalStatus; color?: GoalColor; pinned?: boolean; labels?: string[]; spaces?: string[] }
export type UpdateGoal = Partial<CreateGoal>;

export interface CreateProject {
  name: string; parent?: ParentRef | null; description?: string; status?: ProjectStatus; pinned?: boolean; labels?: string[]; spaces?: string[];
  backlog_list_id?: Id | null;   // append to a named list, or use null for general
}
export type UpdateProject = Partial<CreateProject>;

export interface CreateTask {
  name: string; parent?: ParentRef | null; description?: string; status?: TaskStatus;
  deadline?: DateStr | null; pinned?: boolean; labels?: string[]; spaces?: string[];
  backlog_list_id?: Id | null;   // append to a named list, or use null for general
}
export type UpdateTask = Partial<CreateTask>;

export interface CreateStep { text: string; status?: StepStatus; due?: DateStr | null; environment_ids?: Id[]; pinned?: boolean }
export type UpdateStep = Partial<CreateStep> & { task_id?: Id };
export interface ReorderSteps { step_ids: Id[] }   // every step of the task, in the new order
export interface ReorderChildren { items: Array<{ kind: 'project' | 'task' | 'routine'; id: Id }> }   // every direct child of the goal or project, in the new order

export interface CreateRoutine {
  name: string; parent: ParentRef; description?: string; status?: RoutineStatus; pinned?: boolean;
  weekdays?: Weekday[]; every_n_weeks?: number; anchor_date?: DateStr; time?: string | null;
}
export type UpdateRoutine = Partial<CreateRoutine>;

export interface SetTick { value: TickValue }

export interface CreateComment { body: string }
export type UpdateComment = CreateComment;

export interface CreateEnvironment { name: string; icon?: string | null; color?: EnvironmentColor | null }
export type UpdateEnvironment = Partial<CreateEnvironment>;

export interface CreateBacklogList { name: string }
export type UpdateBacklogList = Partial<{ name: string; position: number }>;
export interface BacklogMove {
  kind: 'project' | 'task'; id: Id;
  list_id: Id | null;   // null = the general Backlog
  index: number;        // 0-based index among the target list's visible items, after removing the moved item
}

// ---------- shared summaries ----------
export interface TaskSummary {
  id: Id; key: ItemKey; name: string; status: TaskStatus; pinned: boolean; deadline: DateStr | null; labels: string[];
  spaces: string[]; effective_spaces: string[];
  progress: Progress;              // steps done+skip / all steps
  step_statuses: StepStatus[];     // in step order, for the segment bar
  environment_ids: Id[];           // distinct, from the task's steps (any status), ascending
  comment_count: number;
  pinned_step_count: number;       // pinned steps with status todo|wip
  updated_at: Timestamp;
}
export interface ProjectSummary { id: Id; key: ItemKey; name: string; status: ProjectStatus; pinned: boolean; labels: string[]; spaces: string[]; effective_spaces: string[]; progress: Progress }
export interface RoutineSummary {
  id: Id; name: string; status: RoutineStatus; pinned: boolean;
  schedule_text: string;           // "every day", "Mon, Wed, Sat", "every other Sat"
  time: string | null;
  scheduled_today: boolean;
  streak: number;
}

export type TreeNode =
  | ({ kind: 'project'; children: TreeNode[] } & ProjectSummary)
  | ({ kind: 'task' } & TaskSummary)
  | ({ kind: 'routine' } & RoutineSummary);

/** For pickers. */
export interface ParentsResponse {
  items: Array<{ kind: 'goal' | 'project'; id: Id; key: ItemKey; name: string; color: GoalColor | null; path: string }>;
}
export interface ProjectOption { id: Id; key: ItemKey; name: string; status: ProjectStatus; breadcrumb: Breadcrumb }
export interface TaskOption { id: Id; key: ItemKey; name: string; status: TaskStatus; breadcrumb: Breadcrumb }

// ---------- GET /api/sidebar ----------
export interface Sidebar {
  today: DateStr;
  counts: { focus: number; board: number; goals: number; routines: number; backlog: number };
  pinned: Array<{
    goal: { id: Id; key: ItemKey; name: string; color: GoalColor; pinned: boolean; progress: Progress };
    projects: Array<{ id: Id; key: ItemKey; name: string; progress: Progress }>;
  }>;
  pinned_projects: Array<{ id: Id; key: ItemKey; name: string; progress: Progress }>;   // pinned projects with no goal above them, by pinned_at
  environments: Array<Environment & { count: number }>;
}

// ---------- GET /api/focus ----------
export interface FocusStep extends Step { pin_age_days: number | null }   // null when not pinned
export interface FocusTaskGroup { task: TaskSummary; breadcrumb: Breadcrumb; steps: FocusStep[] }
export interface FocusRoutineGroup {
  parent: Crumb & { status: GoalStatus | ProjectStatus };
  breadcrumb: Breadcrumb;          // ancestors of the parent (empty for a goal)
  routines: RoutineSummary[];
}
export interface Focus {
  today: DateStr;
  counts: { overdue: number; due_today: number; routines: number; pinned: number };
  due: FocusTaskGroup[];
  routines: FocusRoutineGroup[];
  pinned: FocusTaskGroup[];
  rail: {
    routines: Array<{ id: Id; name: string; scheduled_today: boolean; week: TickRecord[] }>;   // this week's records
    coming_up: Array<Step & { task: { id: Id; key: ItemKey; name: string } }>;
  };
}

// ---------- GET /api/board ----------
export type BoardColumnId = 'todo' | 'in_progress' | 'paused_blocked' | 'done_cancelled';
export type BoardItem =
  | { kind: 'project'; project: { id: Id; key: ItemKey; name: string; status: ProjectStatus; labels: string[]; spaces: string[]; effective_spaces: string[] }; breadcrumb: Breadcrumb; tasks: TaskSummary[] }
  | { kind: 'task'; task: TaskSummary; breadcrumb: Breadcrumb };
export interface Board {
  today: DateStr;
  columns: Array<{ id: BoardColumnId; task_count: number; items: BoardItem[] }>;   // always 4, in this order
}

// ---------- GET /api/backlog ----------
export interface BacklogItem { kind: 'project' | 'task'; id: Id; key: ItemKey; name: string; status: ProjectStatus | TaskStatus; pinned: boolean; breadcrumb: Breadcrumb; labels: string[]; spaces: string[]; effective_spaces: string[] }
export interface Backlog {
  general: BacklogItem[];
  lists: Array<BacklogList & { items: BacklogItem[] }>;
}

// ---------- goals ----------
export interface GoalRow {
  id: Id; key: ItemKey; name: string; color: GoalColor; status: GoalStatus; pinned: boolean; labels: string[];
  spaces: string[]; effective_spaces: string[];
  progress: Progress;
  contents: { projects: number; routines: number; tasks: number };
  pinned_projects: Array<{ id: Id; key: ItemKey; name: string }>;
  last_activity: Timestamp;
}
/** GET /api/labels and GET /api/spaces: names in use, best match first. */
export interface LabelOption { name: string; count: number }

/** Effective spaces are an item's own plus every ancestor's; `inherited_spaces` names the nearest ancestor setting each. */
export interface InheritedSpace { name: string; from: Crumb }
export interface SpacesDetail { effective_spaces: string[]; inherited_spaces: InheritedSpace[] }

export interface GoalsPage { groups: Array<{ status: GoalStatus; goals: GoalRow[] }>; no_goal: ProjectSummary[] }
export interface GoalDetail extends Goal, SpacesDetail { progress: Progress; children: TreeNode[]; links: Link[] }

// ---------- projects / tasks ----------
export interface ProjectDetail extends Project, SpacesDetail {
  breadcrumb: Breadcrumb; progress: Progress; pinned_step_count: number; children: TreeNode[]; links: Link[];
}
export interface TaskDetail extends Task, SpacesDetail {
  breadcrumb: Breadcrumb; progress: Progress; environment_ids: Id[]; pinned_step_count: number; steps: Step[]; links: Link[];
}

// ---------- routines ----------
export interface RoutineRow extends RoutineSummary { breadcrumb: Breadcrumb; week: TickRecord[] }   // this week's records
export interface RoutinesPage { today: DateStr; groups: Array<{ status: RoutineStatus; routines: RoutineRow[] }> }
export interface RoutineDetail extends Routine {
  breadcrumb: Breadcrumb;
  schedule_text: string;
  scheduled_today: boolean;
  streak: number;
  success_rate: number | null;     // 0..1, null when there were no checks or failures
  done_5w: Progress;               // successes / (successes + failures) over the 35-day window
  days: TickRecord[];              // records in the five weeks ending this week
}
```

## Endpoints

### Page reads

| Method | Path | Response |
|---|---|---|
| GET | `/api/sidebar` | `Sidebar` |
| GET | `/api/focus?env=<id>&show_done=<bool>` | `Focus` (both params optional, `show_done` defaults to `false`) |
| GET | `/api/board?pinned=<bool>&goals=<id>,<id>&space=<name>` | `Board` (all params optional; `space` keeps tasks whose effective spaces include it) |
| GET | `/api/backlog?space=<name>` | `Backlog` (`space` optional, filters rows by effective space) |
| GET | `/api/items` | `BacklogItem[]` for every task and project, including closed items, ordered by most recently updated. The All items page filters this response locally. |
| GET | `/api/goals` | `GoalsPage` |
| GET | `/api/goals/:id` | `GoalDetail` |
| GET | `/api/parents?q=<text>&kinds=goal,project,task&exclude_project=<id>&limit=20` | `ParentsResponse` (all params optional) |
| GET | `/api/projects` | `ProjectOption[]` (all projects, ordered by breadcrumb then name) |
| GET | `/api/projects/:id` | `ProjectDetail` |
| GET | `/api/tasks/search?q=<text>` | `TaskOption[]` |
| GET | `/api/labels?q=<text>&limit=20` | `LabelOption[]` (both params optional) |
| GET | `/api/spaces?q=<text>&limit=20` | `LabelOption[]`: spaces, ranked like labels; `count` is items that set the space themselves |
| GET | `/api/tasks/:id` | `TaskDetail` |
| GET | `/api/routines` | `RoutinesPage` |
| GET | `/api/routines/:id` | `RoutineDetail` |
| GET | `/api/environments` | `Environment[]` (by id) |
| GET | `/api/:kind/:id/comments` | `Comment[]`, newest first. `:kind` is a `CommentableKind` |

`/api/tasks/search`: open tasks (not done or cancelled) whose name contains `q` (case-insensitive `LIKE`), or whose key `q` is (see Item keys), that task first. An empty `q` returns the most recently updated open tasks. The limit is 20, ordered by `updated_at` desc. Register it before `/api/tasks/:id`; Axum prefers the static segment anyway.

`/api/labels`: labels attached to at least one item whose name contains `q` (case-insensitive). Name prefix matches come first, then higher usage `count`, then name. `limit` defaults to 20.

### Writes

| Method | Path | Body | Response |
|---|---|---|---|
| POST | `/api/goals` | `CreateGoal` | `Goal` |
| PATCH | `/api/goals/:id` | `UpdateGoal` | `Goal` |
| DELETE | `/api/goals/:id` | | 204 or 409 (see below) |
| POST | `/api/projects` | `CreateProject` | `Project` |
| PATCH | `/api/projects/:id` | `UpdateProject` | `Project` |
| DELETE | `/api/projects/:id` | | 204 or 409 (see below) |
| POST | `/api/tasks` | `CreateTask` | `Task` |
| PATCH | `/api/tasks/:id` | `UpdateTask` | `Task` |
| DELETE | `/api/tasks/:id` | | 204 |
| POST | `/api/tasks/:id/steps` | `CreateStep` | `Step` (appended: `position = max + 1`) |
| PUT | `/api/tasks/:id/steps/order` | `ReorderSteps` | 204 (sets `position` 0..n-1; 400 unless the ids are exactly the task's steps) |
| PUT | `/api/goals/:id/children/order`, `/api/projects/:id/children/order` | `ReorderChildren` | 204 (sets the children's `position` 0..n-1; 400 unless the items are exactly the parent's direct child projects, tasks and routines) |
| PATCH | `/api/steps/:id` | `UpdateStep` | `Step` |
| DELETE | `/api/steps/:id` | | 204 |
| POST | `/api/routines` | `CreateRoutine` | `Routine` |
| PATCH | `/api/routines/:id` | `UpdateRoutine` | `Routine` |
| DELETE | `/api/routines/:id` | | 204 |
| PUT | `/api/routines/:id/ticks/:date` | `SetTick` | `DayTick` (see below) |
| DELETE | `/api/routines/:id/ticks/:date` | | `DayTick` (the effective value after deletion) |
| POST | `/api/:kind/:id/comments` | `CreateComment` | `Comment` |
| PATCH | `/api/comments/:id` | `UpdateComment` | `Comment` |
| DELETE | `/api/comments/:id` | | 204 |
| POST | `/api/environments` | `CreateEnvironment` | `Environment` |
| PATCH | `/api/environments/:id` | `UpdateEnvironment` | `Environment` |
| DELETE | `/api/environments/:id` | | 204 (removes this environment from every step) |
| POST | `/api/backlog/lists` | `CreateBacklogList` | `BacklogList` (`position = max + 1`) |
| PATCH | `/api/backlog/lists/:id` | `UpdateBacklogList` | `BacklogList` |
| DELETE | `/api/backlog/lists/:id` | | 204 (see below) |
| POST | `/api/backlog/move` | `BacklogMove` | 204 |
| POST | `/api/links` | `CreateLink` | `Link` as `from` reads it (see Links) |
| DELETE | `/api/links/:id` | | 204 |

Create defaults: goal `backlog`/`violet`, project `backlog`, task `backlog` with no parent (`todo` if created pinned), step `todo`, routine `building` with `weekdays` all 7, `every_n_weeks` 1, `anchor_date` today.

**Task environment appearance.** REST returns `icon` and `color` for each environment, including environments in the sidebar. The optional `icon` field stores a Phosphor icon name and must match `^[A-Z][A-Za-z0-9]{1,40}$` or be `null`. The client checks whether the icon exists. The optional `color` field accepts `orange`, `blue`, `teal`, `violet`, `slate`, `amber`, `rose`, `green` or `null`. Both default to `null` on create. On PATCH, omit a field to retain it or send `null` to restore its default. The web app uses a MapPin icon and a muted tone for the respective defaults.

**Item deletes.** A goal or project can be deleted only after its child projects, tasks and routines have been moved or deleted. REST returns `409` with an error such as `{"error":"goal 3 has 2 projects, 3 tasks, 1 routine; move or delete them first"}`. Deleting an empty goal or project also deletes its comments. Deleting a task also deletes its steps, their environment assignments, and its comments. Deleting a routine also deletes its ticks and comments. Deleting a step also deletes its environment assignments.

**Step moves.** PATCH a step with a different `task_id` to append it to the destination task.

**Ticks.** `PUT` accepts `success`, `fail` and `skip` for any past date or today. `success` and `fail` upsert a record with `ticked_at = now`. `skip` and `DELETE` both remove the record. Both return the resulting `DayTick`. Future dates return `400`. The calendar cycles success → fail → skip.

**Backlog move.** PATCH a project or task with `backlog_list_id` to append it to a different list. Use `null` for general. To choose a position, use `POST /api/backlog/move`. In one transaction: set the item's `backlog_list_id = list_id`, take the target list's visible items (see the membership rule) in display order without the moved item, insert the item at `index` (clamped), and rewrite `backlog_position = 0..n-1` for all of them. Undo is another move back to the old list and index, which the client remembers.

**Delete list.** In one transaction: set `backlog_list_id = NULL, backlog_position = NULL` on its projects and tasks (they move to the end of the general list), then delete the list.

**Frontend notes.** After any write, invalidate the TanStack Query cache broadly (`sidebar`, the current page, the detail). There's no need to patch caches by hand. The last task used by the New step dialog lives in `localStorage`.

## Derived logic

Data is small. The simplest correct implementation loads the relevant rows, such as all goals and projects for breadcrumbs, and computes in Rust. There's no need for clever SQL.

### Basics

- **Open**: goal or project or task status not in (`done`, `cancelled`). An open step has status `todo` or `wip`.
- **Breadcrumb** of an item: walk the parents up to the root goal and list them root first, excluding the item. A task with no parent has `[]`.
- **Root goal** of a project, task or routine is `breadcrumb[0]` when it is a goal crumb. A parentless task has none.
- **Descendants** of a goal or project: everything reachable through `parent_*` links, including nested projects at any depth.

- **Step environments**: `environment_ids` is a distinct, ascending list of environment IDs. On create, omission defaults to `[]`. On PATCH, omit the field to keep the current set or send an array to replace it. Send `[]` to clear the set. Task `environment_ids` is the distinct, ascending union across all of its steps.

### Item keys

- Goals, projects and tasks have a human-readable `key` such as `G-1`, `P-2` or `T-3`, next to their `id`, which stays the primary key that every route and tool argument uses. Routines, steps and comments have none.
- One number sequence is shared by all three types, so the number alone is unique across goals, projects and tasks. Only the number is stored (the `number` column, migration `0008`); the prefix comes from the current type, `G` goal, `P` project, `T` task. The number stays with the item, so a future type conversion keeps it and changes only the prefix.
- A new item takes the next number from the `item_numbers` counter (SQLite `AUTOINCREMENT`, through an insert trigger). A number is never reused, even after its item is deleted. Migration `0008` numbered the existing items in creation order (`created_at`, then goals, projects, tasks, then id).
- Every response that carries a goal, project or task includes its `key`: entities and details, summaries and rows, breadcrumbs (`Crumb`), backlog items, board items, Focus task groups, sidebar entries, picker options and search hits.
- **Lookup** goes by the number: a key is a `G`, `P` or `T` prefix in any case, `-`, then digits. The prefix is not checked against the type, so `p-3` finds the task `T-3`; responses always carry the current key. Lookups are every MCP tool argument that names a goal, project or task (see Keys in tool arguments), the MCP `search` query, `/api/tasks/search` and `/api/parents`.

### Labels

- Goals, projects and tasks carry `labels: string[]`, ordered by name case-insensitively. Steps and routines have none.
- Create and PATCH take `labels: string[]`, which replaces the whole set. Omit it to keep the set and send `[]` to clear it.
- Normalization (shared by REST and MCP): trim each label and join inner whitespace runs with `-` (`"deep work"` → `"deep-work"`). Empty labels return `labels must not be empty`, and labels longer than 50 characters return `labels must be at most 50 characters`. Duplicates are dropped case-insensitively, keeping the first.
- Labels match case-insensitively everywhere. An existing label keeps the casing it was first created with, so sending `"HEALTH"` links to an existing `"health"`.
- There is no label management. A label is created on first use and deleted by the write that removes its last link. Deleting an item removes its links.

### Spaces

- A space is a scope such as `homelab`, `household` or `android-launcher`, for narrowing searches and pages. Goals, projects and tasks carry their own `spaces: string[]`, stored in `spaces` and `item_spaces` (migration `0006`) with exactly the label rules above: same normalization (errors say `spaces …`), case-insensitive matching with the first casing kept, replace-the-whole-set writes, created on first use and deleted with their last link.
- **Inheritance is a union.** An item's `effective_spaces` are its own spaces plus those of every ancestor (task → parent projects → goal), sorted case-insensitively. A task tagged `android` under a `homelab` goal is in `{android, homelab}`. A child can add spaces but cannot remove inherited ones. Steps, routines and comments have no spaces of their own and use their parent's effective set.
- Detail pages (`GoalDetail`, `ProjectDetail`, `TaskDetail`) return `spaces`, `effective_spaces` and `inherited_spaces` (each inherited name with the nearest ancestor crumb that sets it). `RoutineDetail` returns `effective_spaces`. Board cards, Backlog rows, All items rows, Goals rows and tree children return `spaces` and `effective_spaces`.
- Filters take one space name, match it case-insensitively against the effective set, and are optional everywhere: `/api/board` and `/api/backlog` take `space`, and so do the MCP tools `search`, `get_outline`, `search_tasks` and `get_backlog`.

### Parent search

- `q` defaults to an empty string. Match a case-insensitive substring in the item's name or path. A `q` that is a key (see Item keys) also matches the goal or project with that number, ranked first.
- `kinds` defaults to `goal,project`. Pass a comma-separated subset of `goal`, `project` and `task`; the link picker asks for all three. Tasks get the same `path` as projects. `exclude_project` removes the given project and all its descendants.
- `path` joins ancestor names root first with ` › `, excluding the item itself. Goals have an empty path and projects have `color: null`.
- Name prefix matches come first, then goals before projects before tasks, then case-insensitive name, with id breaking ties. For an empty query, all names qualify as prefix matches. Return the first `limit` items (default 20).

### Links

- A link joins two goals, projects or tasks in any combination. `type` is read from the `from` side: `blocks` (inverse `blocked_by`), `depends_on` (inverse `required_by`) or the symmetric `relates_to`. The registry is `links::TYPES` on the server and `linkTypes` in the web.
- `CreateLink` is `{type, from: {kind, id}, to: {kind, id}}` and accepts all five names. An inverse name is stored as its counterpart with `from` and `to` swapped, and `relates_to` stores the smaller (kind, id) first. Creating a link that exists returns the existing one, so A–B and B–A can't both exist.
- Errors (400): an unknown type, a kind other than goal, project or task, or a link from an item to itself. A missing item is 404.
- `GoalDetail`, `ProjectDetail` and `TaskDetail` include `links: Link[]`, ordered by type (`blocks`, `blocked_by`, `depends_on`, `required_by`, `relates_to`) and then creation:

  ```ts
  interface Link {
    id: Id; type: string; label: string;   // as this item reads it, e.g. "blocked_by", "is blocked by"
    item: { kind: 'goal' | 'project' | 'task'; id: Id; key: ItemKey; name: string; status: string };
  }
  ```
- Deleting a goal, project or task deletes its links in both directions (database triggers), and item deletes count them under `links`.

### Progress

- **Task progress**: `done` = steps with status `done` or `skip`, and `total` = all steps.
- **Goal / project progress**: over descendant tasks with status ≠ `cancelled`: `done` = those with status `done`, and `total` = their count. With no tasks it is `{0, 0}`.
- **Goal contents**: counts of descendant projects, routines and tasks at any depth, with every status.
- **Goal last activity**: the max of `updated_at` over the goal and its descendant projects, tasks, steps and routines, and `ticked_at` of its descendant routines' ticks.
- **pinned_step_count**: pinned open steps of the task, or of all descendant tasks for a project.

### Pin age

`pin_age_days = today − local_date(pinned_at)` in whole days, where `local_date` converts the UTC timestamp to the server's local date. `0` renders as "new". A value greater than `10` renders red. Only steps carry it in responses.

### Routine schedule

- `scheduled(r, d)` is true when `weekday(d) ∈ r.weekdays` **and** `weeks_between(monday(r.anchor_date), monday(d)).rem_euclid(r.every_n_weeks) == 0`.
- **schedule_text**: no weekdays gives `"not scheduled"`. All 7 days with n = 1 gives `"every day"`. Otherwise the day list is the short names in Mon..Sun order, joined with `", "` (e.g. `"Mon, Wed, Sat"`). n = 1 gives the day list, n = 2 gives `"every other " + days`, and n > 2 gives `"every {n} weeks on " + days`. `time` is not part of it.

### Routine history and end-of-day job

Past days have their stored result (`success` or `fail`), or `skip` if there is no record. Schedule changes leave stored history intact. Today is `pending` when scheduled and unticked. An unscheduled, unticked today is `skip`. Future days are `future` in the calendar.

Responses carry only stored records, never future dates, and no separate today field. A routine's `scheduled_today` plus the absence of a record for today means pending. REST lists records as sparse `TickRecord`s, and today's `ticked_at` comes from its record. MCP returns the same lists as runs (see MCP tools).

At each server-local midnight the job inserts `fail` for the preceding day for each currently `building` routine that was scheduled for that date, existed on that local date, and has no tick for it. It records the last processed date in `meta`. On startup it processes each unprocessed date through yesterday using the current schedule. On first run it records yesterday without backfilling.

### Streak

Read stored results backwards from today, or from yesterday when today is pending. Each `success` adds one, and the first `fail` ends the streak. Gaps don't break it.

### 5-week window, success rate, done

- `RoutineDetail.days` covers the five Monday-through-Sunday weeks ending this week. `RoutineRow.week` and `rail.routines[].week` cover the current week.
- REST and MCP day arrays list only stored results and today's `pending` if applicable. Days not listed are skipped within the window through today. Future dates are omitted.
- `done_5w = {done: #success, total: #success + #fail}` over the five-week window. `success_rate = done / total`, or `null` when `total == 0`.

### Focus

Before applying the env filter, drop steps whose task is `done` or `cancelled`.
`env` filter: when given, only steps whose `environment_ids` contains that ID take part (routines are unaffected).

- **Due**: open steps with `due <= today`.
- **Pinned**: open pinned steps that are not in Due.
- **show_done=true** additionally includes steps with status `done` or `skip` whose `local_date(updated_at) == today` and that would otherwise qualify (`due <= today` goes to Due, pinned goes to Pinned, Due taking precedence).
- Both sections are grouped by task (`FocusTaskGroup`), with steps in `position` order. Due groups are ordered by their earliest `due`. Pinned groups are ordered by their oldest `pinned_at`.
- **Routines today**: routines with `status = building`, `pinned`, and `scheduled(r, today)`, whatever their tick (a ticked one shows "undo"). Order them by `time` (nulls last), then by id. Group them by direct parent in order of first appearance.
- **counts** (after the env filter, ignoring `show_done`): `overdue` = open Due steps with `due < today`, `due_today` = open Due steps with `due == today`, `routines` = the number of routines today, and `pinned` = open steps in Pinned.
- **rail.routines**: routines with `status = building` and `pinned`, ordered by `time` (nulls last), then by id, each with the current week.
- **rail.coming_up**: open steps with `today < due <= today + 30`, after the env filter, ordered by `due` then by id.

### Sidebar

- `counts.focus` = open Due steps + open Pinned steps (no env filter) + routines today whose today value is `pending`.
- `counts.board` = pinned open tasks. `counts.goals` = open goals. `counts.routines` = routines with status `building`. `counts.backlog` = all backlog items (general plus lists).
- **pinned**: every goal that is pinned **or** has a pinned descendant project. `goal.pinned` tells the UI whether to mute it. `projects` is the pinned descendant projects of that goal, flat, ordered by `pinned_at`. Goals are ordered by id.
- **environments[].count**: the number of steps in Due ∪ Pinned (open, no env filter) with that environment. A step contributes once to each of its environments.

### Board

- `pinned=true` (the default) includes only pinned tasks. `pinned=false` includes all tasks subject to the column and goal rules.
- `goals` is a comma-separated list of positive goal IDs. With a nonempty list, include tasks whose goal is in the list, including tasks nested under any number of projects. Omit `goals` or pass an empty value to include all goals and tasks without a goal.
- Columns: `todo` ← backlog + todo (a pinned task is normally past backlog), `in_progress` ← in_progress, `paused_blocked` ← paused + blocked, and `done_cancelled` ← done + cancelled with `local_date(updated_at) >= today − 6` (the last 7 days, today included).
- A task whose **direct** parent is a project goes into a `project` item for that project. A project shows up in every column where at least one of its tasks matches the filters. Its `breadcrumb` is the project's own breadcrumb. Every other task is a `task` item with the task's breadcrumb.
- Ordering: tasks by `pinned_at` ascending (null first), then by ID. A project item sits where its first task would sit.
- `task_count` counts tasks, not items.
- Dropping a card on a column is a client-side `PATCH /api/tasks/:id {status}` using the column's first status (`todo`, `in_progress`, `paused`, `done`).

### Backlog membership

- Members are projects and tasks whose own status is `backlog` (any parent, or none). An item that leaves `backlog` keeps its `backlog_list_id` and `backlog_position`, so it returns to the same place if set back.
- An item with `backlog_list_id = NULL` is in `general`. Otherwise it is in that list.
- Order within a list: `backlog_position` ascending, with `NULL` last, then `created_at` ascending. Projects and tasks share one ordering.
- Lists are ordered by `position`, then by id. A newly created project or task lands at the end of the general list (or of `backlog_list_id` for a project or task created from a list).

### Goals and routines pages

- `GoalsPage.groups` has only non-empty groups, in the order `in_progress, formalized, backlog, paused, blocked, done, cancelled`, with goals by id inside each group. `GoalsPage.no_goal` lists projects without a parent by id, with their progress; their subtrees count toward no goal.
- `RoutinesPage.groups` has only non-empty groups, in the order `building, draft, paused, accomplished, failed`, with routines by id inside each group.
- `TreeNode` children, as on the goal and project detail pages, are in their manual order. A goal's or project's direct child projects, tasks and routines share one `position` space per parent (ties: projects, tasks, routines, then id); each level is ordered independently. A new child, and an item moved to a new parent, goes to the end (`max + 1` across the three tables). Tasks without a parent ignore `position`. `position` is not part of any response. A project node includes its full subtree.

## MCP tools

The MCP endpoint is `/mcp` over stateless streamable HTTP, supporting only protocol version `2026-07-28`. Requests require the `MCP-Protocol-Version` and `Mcp-Method` headers and protocol version, client capabilities and client info in `_meta`; `tools/call` also requires the tool name in `Mcp-Name`. There is no initialize handshake or session. Responses use JSON. GET and DELETE are not supported. Tools share validation and mutations with REST. Results are JSON in text content, except `get_outline` and `get_hierarchy`, which return plain text. Tool errors set `isError: true` and carry the error message in text content.

Tools declare read-only, additive, in-place modification, or destructive annotations; all are limited to the local database.

| Tool | Arguments | Returns |
|---|---|---|
| `get_version` | | `{version: string}` |
| `get_focus` | `env_id?: Id, show_done?: boolean, compact?: boolean` | Compact Focus by default. Pass `compact: false` for full `Focus`. |
| `get_backlog` | `space?: string` | `Backlog` (projects and tasks in `backlog` status), only rows in `space` when given |
| `list_goals` | | `GoalsPage` |
| `list_routines` | | `RoutinesPage` |
| `list_environments` | | `{id: Id, name: string}[]` |
| `list_spaces` | | `{name, count, inherited_count}[]`, most used first: `count` is items that set the space themselves, `inherited_count` items that only inherit it |
| `get_item` | `kind: ItemKind, id: Id` or `key: string` | The matching detail type. `key` (such as `T-3`) finds a goal, project or task, see Item keys. |
| `search_tasks` | `q: string, space?: string` | Up to 20 open tasks (in `space` when given), most recently updated first. An empty query matches all open tasks. |
| `search` | `query: string, kinds?: SearchKind[], limit?: number (1–50, default 10), min_score?: number (default 0.35), include_done?: boolean, space?: string` | `SearchHit[]`, best first. See "Semantic search" below. |
| `get_outline` | `include_done?: boolean, steps?: boolean, root?: {kind: ItemKind, id: Id} \| {key: string}, space?: string` | Text outline of the whole hierarchy or of `root`'s subtree. |
| `get_hierarchy` | `kind: SearchKind, id: Id` or `key: string` | Text: the item's ancestor chain from the root down to the item. |
| `create_goal` | `CreateGoal` | `Goal` |
| `create_project` | `CreateProject` | `Project` |
| `create_task` | `CreateTask` | `Task` |
| `create_routine` | `CreateRoutine` | `Routine` |
| `add_step` | `{task_id: Id}` or `{task_key: string}`, + `CreateStep` | `Step` |
| `add_steps` | `{task_id: Id}` or `{task_key: string}`, + `{steps: CreateStep[]}` | `Step[]` in input order. The batch is atomic. |
| `update_goal` | `{id: Id}` or `{key: string}`, + `UpdateGoal` | `Goal` |
| `update_project` | `{id: Id}` or `{key: string}`, + `UpdateProject` | `Project` |
| `update_task` | `{id: Id}` or `{key: string}`, + `UpdateTask` | `Task` |
| `update_step` | `{id: Id}` + `UpdateStep` (`task_key` may replace `task_id`) | `Step` |
| `update_routine` | `{id: Id}` + `UpdateRoutine` | `Routine` |
| `list_comments` | `kind: ItemKind, id: Id` or `key: string` | `Comment[]`, newest first |
| `add_comment` | `kind: ItemKind, id: Id` or `key: string`, `body: string` | `Comment` |
| `edit_comment` | `id: Id, body: string` | `Comment` |
| `delete_comment` | `id: Id` | `{kind: "comment", id, deleted: {comments: 1}}` |
| `delete_item` | `kind: ItemKind \| "step", id: Id` or `key: string` | `{kind, id, deleted}`, with nonzero counts by table name |
| `reorder_children` | `parent_kind: "goal" \| "project", parent_id: Id` or `parent_key: string`, `items: Array<{kind, id} \| {key}>` | `{children: [{kind, id, key?, name}]}` in the new order (`key` on projects and tasks). Same validation as REST. |
| `add_link` | `type: LinkType, from: {kind, id} \| {key}, to: {kind, id} \| {key}` | `Link` as `from` reads it. See Links. |
| `delete_link` | `id: Id` | `{id, deleted: true}` |
| `tick_routine` | `routine_id: Id, date?: DateStr, value: SetTick["value"]` | `{date: DateStr, value: EffectiveTick, streak: number}` |

`ItemKind` is one of `goal`, `project`, `task` or `routine`. On update, send fields directly alongside `id`. Each update tool advertises its own status enum in `tools/list`. Omit a field to retain its value. Use `null` to clear nullable fields. Use `{kind, id}` or `{key}` for parents and `null` for a standalone project or task. Use YYYY-MM-DD for dates. Sending `environment_ids` or `labels` replaces the whole set. Send `[]` to clear it. `create_goal`, `create_project`, `create_task` and their update tools accept `labels` and `spaces` with the REST normalization, and `get_item`, `list_goals` and `get_backlog` return them (`get_item` adds `effective_spaces` and `inherited_spaces`).

**Keys in tool arguments.** Every argument that names a goal, project or task also takes its key (see Item keys), and all tools resolve keys the same way before running: `key` replaces `kind` and `id` (or `id` alone on `update_goal`, `update_project` and `update_task`), `{key}` replaces `{kind, id}` in `parent`, `root`, `reorder_children` items and `add_link`'s `from` and `to`, `task_key` replaces `task_id`, and `parent_key` replaces `parent_kind` and `parent_id`. The prefix is not checked, but the resolved item's type must fit, or the tool errors, e.g. `G-1 is a goal, but update_task needs a task` or `T-2 is a task, but parent needs a goal or project`. A call with neither form errors with `Pass key (such as T-3), or id` (or the matching field names). The CLI mirrors these as `--key`, `--task-key` and `--parent-key`.

MCP and CLI environment objects contain only `id` and `name`.

Compact Focus has exactly `due`, `routines` and `pinned`. Due and pinned groups have `task: {id, key, name, status, deadline}` and `steps: [{id, text, status, due}]`. Routine groups have `parent: {kind, id, name, status, color?}` and `routines: [{id, name, status, today}]`, where `today` is an `EffectiveTick` value.

**Routine days are runs in MCP.** Wherever REST returns `TickRecord[]` (`RoutineDetail.days`, `RoutineRow.week`, the full Focus `rail.routines[].week`), MCP returns runs of consecutive dates with the same value instead: `Array<{ from: DateStr; to: DateStr; value: 'success' | 'fail' }>`, oldest first, with `from == to` for a single day. Gaps between runs are skipped days. Runs never include future dates. There is no `ticked_at` and no separate today field: today is in a run if it has a record; otherwise it is pending when `scheduled_today` is true, else skipped.

Tick dates default to today. Use `success` or `fail` to store a result and `skip` to delete it. `value` is the effective value for the requested date after the write, in the same transaction as the returned streak.

`delete_item` follows the item deletion rules above. For a goal or project with children, it returns a tool error with the same message as REST. On success, the `deleted` counts include the requested item and rows removed by the cascade, including `routine_ticks`, `step_environments`, `item_labels`, `item_spaces` and `links` when present.

### Outline and hierarchy text

`get_outline` and `get_hierarchy` need no model; they read the main database. Lines are indented two spaces per level. A goal, project or task line leads with its key and ends with its id: `<key> <name> [status] (id <id>)`, such as `T-19 Register for telc [todo] (id 42)`. Routines and steps have no keys and read `R<id> <name> (<schedule>) [status]` and `S<id> <text> [status]`, such as `R4 Lessons with the tutor (Tue, Thu) [building]`.

`get_outline` lists goals by ID, each followed by its children in their manual order (the order of `get_item` children), then a `No goal` line with the parentless projects (by ID, each with its subtree) and then the parentless tasks (by position) indented under it. The line is left out when both are empty. `steps: true` adds each task's steps in their order. Unless `include_done` is true, closed items are hidden together with their subtrees. Closed means done, cancelled or accomplished, and for steps done or skip. `root` always shows the root line itself. A missing root is a tool error such as `task 9 not found`.

`space` keeps only subtrees in that effective space. An item that sets the space keeps its whole subtree, since everything under it inherits the space. An ancestor outside the space stays as a context line ending in ` (outside space)` when something below it sets the space, and everything else is left out; so is the `No goal` line when nothing under it matches. With `root`, a root that already inherits the space shows its whole subtree. For example, `space: "android"`:

```
G-3 Homelab [in_progress] (id 3) (outside space)
  P-9 Android launcher [todo] (id 9)
    T-21 Icon pack [todo] (id 21)
```

`get_hierarchy` returns the chain from the root (a goal, or a parentless project or task) down to the item, at increasing depth, so nested projects show at every level. For a comment the chain is its owner's, followed by `C<id> comment: <first 80 characters of the body>`. An unknown item is a tool error such as `step 999 not found`.

### Semantic search

`SearchKind` is `goal`, `project`, `task`, `routine`, `step` or `comment`.

```ts
type PathItem = { kind: SearchKind; id: Id; key?: ItemKey; name: string };   // key on goals, projects and tasks
type SearchHit = {
  kind: SearchKind; id: Id;
  key?: ItemKey;     // goals, projects and tasks
  exact?: true;      // the query named this item's key
  name?: string;     // goals, projects, tasks, routines
  text?: string;     // steps and comments; at most 160 characters, whitespace collapsed
  status?: string;   // everything except comments
  parent?: PathItem; // comments only: the item the comment belongs to
  path: PathItem[];  // ancestors from the root (a goal, or a parentless project or task) down to the direct parent (for comments, the parent's ancestors)
  spaces: string[];  // effective spaces: the hit's own plus every ancestor's
  score: number;     // cosine similarity, 3 decimals; 1 for exact key hits
};
```

**Keys in the query.** Every key in the query (such as `T-3` in `"what's left on T-3?"`, any case, see Item keys) that names an existing goal, project or task comes first, in query order, as a hit with `exact: true` and score 1. Exact hits ignore `kinds`, `space`, `include_done` and `min_score`, since the query names the item; semantic hits follow without repeating them. Keys resolve from the main database, so while semantic search is disabled or warming up a query with a known key returns only its exact hits instead of the error below.

Ranking is pure semantic cosine similarity. There is no keyword fusion. The model is EmbeddingGemma 300M (fastembed `EmbeddingGemma300MQ4`, 4-bit ONNX, 768 dimensions, CPU). It is multilingual, so a German query finds English items. Documents use the prompt `title: none | text: …` and queries use `task: search result | query: …`. Inputs are truncated to 2048 tokens. Each goal, project, task, routine, step and comment is one document. Its text names the kind and includes the ancestor names, the labels, the effective spaces and the description, e.g. `Task: Register for the telc B1 exam. In: Get citizenship › Pass telc B1 test. Labels: paperwork. Spaces: paperwork. …`. A step's path ends with its task, and a comment's path ends with its owner.

Search keeps hits whose unrounded cosine score is at least **0.35** by default. This cutoff was calibrated on English, German and paraphrased queries against the demo data. `min_score` overrides the cutoff and is clamped to 0–1. Use `min_score: 0` (CLI `--min-score 0`) to get raw ranked matches. `limit` caps the number of hits after filtering. An empty array is valid. Use `get_outline` to browse.

Unless `include_done` is true, hits that are closed, or that sit under a closed ancestor, are dropped. Closed has the same meaning as in the outline. `kinds` restricts the kinds returned, and `space` keeps hits whose effective spaces include it (case-insensitive). Both filter after scoring over every stored vector, so `limit` still fills. Hits for items deleted since the last index sync are dropped too.

Search is disabled unless the server runs with `GOALIATH_ACCEPT_GEMMA_TERMS=true`. Without it, `search` returns the tool error `Semantic search is disabled: set GOALIATH_ACCEPT_GEMMA_TERMS=true to accept the Gemma terms (https://ai.google.dev/gemma/terms) and enable it.` When enabled, a background task downloads the model on first start, then loads it and indexes. Until the first full sync finishes, `search` returns an error instead of partial results: `Semantic search is warming up: the model is downloading or loading. Try again shortly.` or `Semantic search index is warming up (N/M documents). Try again shortly.` If loading fails, the error is `Semantic search is unavailable: <reason>`.

Vectors live in a separate cache file, `embeddings.db`, with a `docs(kind, id, hash, vector)` table. Ranking is a brute-force `vec_distance_cosine` scan using sqlite-vec. The main database has no search tables. Deleting the cache file is always safe, because the next start rebuilds it, and a schema or model version change rebuilds it too. After any commit to the main database (detected through `PRAGMA data_version`, polled every 1.5 s), a background sync re-embeds only the documents whose text hash changed, which includes descendants whose ancestor was renamed. It also deletes vectors for removed items. Writes never wait for embedding.
