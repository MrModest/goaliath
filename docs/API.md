# Goaliath API contract

The source of truth for the server (`apps/server`) and the web app (`apps/web`). `docs/SPEC.md` describes the product, and this file defines the wire format and the derived logic. The schema lives in `apps/server/migrations/`.

## Conventions

- REST endpoints are under `/api`. Requests and responses use JSON with `snake_case` keys. There is no auth.
- **Tickets** are goals, projects, tasks and routines. They share one table and are named by key (`:key` below, such as `T-3`; see Ticket keys). Steps, comments, links, environments and backlog lists are named by a lowercase UUIDv7 (`:id` below). Paths use `:key` and `:id` for readability. In Axum 0.8, write them as `{key}` and `{id}`.
- **Dates** are `"YYYY-MM-DD"` strings. **Timestamps** are RFC3339 UTC strings with second precision (`"2026-12-07T09:12:00Z"`). The frontend formats timestamps in the browser's local time.
- **Today** is the server's local date (`chrono::Local::now().date_naive()`, driven by the `TZ` env var). Every page response that needs it includes `today`, and the frontend must use that value, not the browser's clock, for "overdue", "today", "Tue 8" and similar labels.
- **Create** (`POST`) returns the created entity with `201`. **Update** (`PATCH`) returns the updated entity with `200`. A successful **Delete** returns `204`.
- **PATCH semantics**: an absent key leaves the field unchanged, and `null` clears a nullable field. (In Rust, use `Option<Option<T>>` with `#[serde(default, with = "::serde_with::rust::double_option")]` or an equivalent.)
- **Pinning**: send `pinned: true|false`. The server sets `pinned_at = now` when the value goes from false to true and sets it to `null` when it goes to false. Clients never send `pinned_at`. Pinning a task whose status is `backlog` also sets its status to `todo`; unpinning leaves the status alone.
- `updated_at` is bumped by the server on every PATCH of that row.
- **Parent** is written as the parent's key (`"parent": "P-2"`) and read as `ParentRef = {kind: "goal" | "project", key}`. `null` means no parent. Routines need one on create. The parent must be a goal or project, and a ticket can't become its own ancestor (`400`). Goals may have a parent in the API, but the web app doesn't offer one.
- **Errors** use the HTTP status code (`400` for validation, `404` for unknown keys or ids, `409` for refused deletes, `500` for server failures) and the body `{"error": "human readable message"}`. Missing or mistyped inputs report the field, for example `name is required` or `parent must be a key such as P-2`. Invalid enum values include the allowed values for that ticket kind. An unknown key reports the key, for example `T-99 not found`. A ticket path with something other than a key, such as the old `/api/tickets/42`, returns `400` with `Invalid key '42'; expected a prefix and a number such as G-1, P-2, T-3 or R-4`. An unknown step, comment or other row reports its kind and id, for example `step 01a2… not found`.
- **Names, step text and comment bodies** are trimmed on write. Empty values return `name must not be empty`, `text must not be empty` or `body must not be empty`.
- **Parsing** of `@env` and `today` / `tomorrow` / weekday names in step input happens only in the frontend. The API takes structured fields.

## Types

Copy this block verbatim into `apps/web/src/lib/api-types.ts`.

```ts
// ---------- primitives ----------
/** A lowercase UUIDv7 string: steps, comments, links, environments and backlog lists. */
export type Uuid = string;
export type DateStr = string;      // "YYYY-MM-DD"
export type Timestamp = string;    // RFC3339 UTC, "2026-12-07T09:12:00Z"

export type GoalStatus = 'backlog' | 'formalized' | 'in_progress' | 'paused' | 'blocked' | 'done' | 'cancelled';
export type ProjectStatus = 'backlog' | 'todo' | 'in_progress' | 'paused' | 'blocked' | 'done' | 'cancelled';
export type TaskStatus = 'backlog' | 'todo' | 'in_progress' | 'paused' | 'blocked' | 'done' | 'cancelled';
export type StepStatus = 'todo' | 'wip' | 'done' | 'skip';
export type RoutineStatus = 'backlog' | 'paused' | 'building' | 'accomplished' | 'failed';

/** Stored tick values. */
export type TickValue = 'success' | 'fail' | 'skip';
export type EffectiveTick = TickValue | 'pending' | 'future';

/** ISO weekday: 1 = Mon ... 7 = Sun. */
export type Weekday = 1 | 2 | 3 | 4 | 5 | 6 | 7;

/** Goals, projects, tasks and routines are tickets. */
export type TicketKind = 'goal' | 'project' | 'task' | 'routine';
export type ParentKind = 'goal' | 'project';

/** A ticket's key, such as "G-1", "P-2", "T-3" or "R-4": the API names tickets by key (see Ticket keys). */
export type ItemKey = string;

/** A ticket's parent as responses give it. Requests pass the parent's key instead. */
export interface ParentRef { kind: ParentKind; key: ItemKey }
export interface ItemRef { kind: TicketKind; key: ItemKey }

/** Ancestors only, root first, the ticket itself excluded. */
export interface Crumb { kind: TicketKind; key: ItemKey; name: string }
export type Breadcrumb = Crumb[];

export interface Progress { done: number; total: number }

export interface ApiError { error: string }

// ---------- entities (returned by create / update) ----------
export interface Goal {
  kind: 'goal'; key: ItemKey; name: string; description: string; status: GoalStatus; parent: ParentRef | null; labels: string[]; spaces: string[];
  pinned: boolean; pinned_at: Timestamp | null; created_at: Timestamp; updated_at: Timestamp;
}
export interface Project {
  kind: 'project'; key: ItemKey; name: string; description: string; status: ProjectStatus; parent: ParentRef | null; labels: string[]; spaces: string[];
  pinned: boolean; pinned_at: Timestamp | null; created_at: Timestamp; updated_at: Timestamp;
}
export interface Task {
  kind: 'task'; key: ItemKey; name: string; description: string; status: TaskStatus; parent: ParentRef | null;
  deadline: DateStr | null; labels: string[]; spaces: string[];
  pinned: boolean; pinned_at: Timestamp | null; created_at: Timestamp; updated_at: Timestamp;
}
export interface Step {
  id: Uuid; task_key: ItemKey; text: string; status: StepStatus; due: DateStr | null;
  environment_ids: Uuid[]; position: number;
  pinned: boolean; pinned_at: Timestamp | null; created_at: Timestamp; updated_at: Timestamp;
}
export interface Routine {
  kind: 'routine'; key: ItemKey; name: string; description: string; status: RoutineStatus;
  /** Null only when the parent was removed outside the API. */
  parent: ParentRef | null; labels: string[]; spaces: string[];
  weekdays: Weekday[];          // sorted ascending
  every_n_weeks: number;        // >= 1
  anchor_date: DateStr;
  time: string | null;          // "HH:MM", display only
  pinned: boolean; pinned_at: Timestamp | null; created_at: Timestamp; updated_at: Timestamp;
}
export interface Comment { id: Uuid; body: string; created_at: Timestamp; updated_at: Timestamp }
export type EnvironmentColor = 'orange' | 'blue' | 'teal' | 'violet' | 'slate' | 'amber' | 'rose' | 'green';
export interface Environment { id: Uuid; name: string; icon: string | null; color: EnvironmentColor | null }
export interface BacklogList { id: Uuid; name: string; position: number }

/** A stored routine tick. Lists hold only these: a missing past date is skip, and today without one is pending when `scheduled_today`. */
export interface TickRecord { date: DateStr; value: 'success' | 'fail'; ticked_at: Timestamp }
/** The effective value of one day, as returned by the tick endpoints. `ticked_at` is null without a stored tick. */
export interface DayTick { date: DateStr; value: EffectiveTick; ticked_at: Timestamp | null }

// ---------- request bodies ----------
/** `labels` and `spaces` (own spaces) replace the whole set (see Labels below). `parent` is a goal's or project's key. */
export interface CreateGoal { name: string; parent?: ItemKey | null; description?: string; status?: GoalStatus; pinned?: boolean; labels?: string[]; spaces?: string[] }
export type UpdateGoal = Partial<CreateGoal>;

export interface CreateProject {
  name: string; parent?: ItemKey | null; description?: string; status?: ProjectStatus; pinned?: boolean; labels?: string[]; spaces?: string[];
  backlog_list_id?: Uuid | null;   // drop the project into a backlog list (appended at the end)
}
export type UpdateProject = Partial<CreateProject>;

export interface CreateTask {
  name: string; parent?: ItemKey | null; description?: string; status?: TaskStatus;
  deadline?: DateStr | null; pinned?: boolean; labels?: string[]; spaces?: string[];
  backlog_list_id?: Uuid | null;   // create only: drop the new task into a backlog list (appended at the end)
}
export type UpdateTask = Partial<Omit<CreateTask, 'backlog_list_id'>>;

/** `environment_ids` on update replaces the whole set. */
export interface CreateStep { text: string; status?: StepStatus; due?: DateStr | null; environment_ids?: Uuid[]; pinned?: boolean }
/** `task_key` moves the step to another task. */
export type UpdateStep = Partial<CreateStep & { task_key: ItemKey }>;
export interface ReorderSteps { step_ids: Uuid[] }   // every step of the task, in the new order
export interface ReorderChildren { keys: ItemKey[] }   // every direct child of the goal or project, in the new order

export interface CreateRoutine {
  name: string; parent: ItemKey; description?: string; status?: RoutineStatus; pinned?: boolean; labels?: string[]; spaces?: string[];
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
  key: ItemKey;          // a project or task
  list_id: Uuid | null;   // null = the general Backlog
  index: number;        // 0-based index among the target list's visible items, after removing the moved item
}

// ---------- shared summaries ----------
export interface TaskSummary {
  kind: 'task'; key: ItemKey; name: string; status: TaskStatus; pinned: boolean; deadline: DateStr | null; labels: string[];
  spaces: string[]; effective_spaces: string[];
  progress: Progress;              // steps done+skip / all steps
  step_statuses: StepStatus[];     // in step order, for the segment bar
  comment_count: number;
  pinned_step_count: number;       // pinned steps with status todo|wip
  environment_ids: Uuid[];         // the environments of its open steps
  updated_at: Timestamp;
}
export interface ProjectSummary { kind: 'project'; key: ItemKey; name: string; status: ProjectStatus; pinned: boolean; labels: string[]; spaces: string[]; effective_spaces: string[]; progress: Progress }
export interface RoutineSummary {
  kind: 'routine'; key: ItemKey; name: string; status: RoutineStatus; pinned: boolean;
  labels: string[]; spaces: string[]; effective_spaces: string[];
  schedule_text: string;           // "every day", "Mon, Wed, Sat", "every other Sat"
  time: string | null;
  scheduled_today: boolean;
  streak: number;
}

export type TreeNode =
  | ({ children: TreeNode[] } & ProjectSummary)
  | TaskSummary
  | RoutineSummary;

/** For pickers. */
export interface ProjectOption { kind: 'project'; key: ItemKey; name: string; status: ProjectStatus; breadcrumb: Breadcrumb }
export interface TaskOption { kind: 'task'; key: ItemKey; name: string; status: TaskStatus; breadcrumb: Breadcrumb }

// ---------- GET /api/parents?q=&kinds=goal,project&exclude=&limit= ----------
/** `exclude` is a key: that ticket and everything under it are left out. */
export interface ParentOption { kind: TicketKind; key: ItemKey; name: string; path: string }
export interface Parents { items: ParentOption[] }

// ---------- GET /api/sidebar ----------
export interface Sidebar {
  today: DateStr;
  counts: { focus: number; board: number; goals: number; routines: number; backlog: number };
  pinned: Array<{
    goal: { kind: 'goal'; key: ItemKey; name: string; pinned: boolean; progress: Progress };
    projects: Array<{ kind: 'project'; key: ItemKey; name: string; progress: Progress }>;
  }>;
  /** Pinned projects with no goal above them, shown after the goal groups. */
  pinned_projects: Array<{ kind: 'project'; key: ItemKey; name: string; progress: Progress }>;
  environments: Array<Environment & { count: number }>;
}

// ---------- GET /api/focus ----------
export interface FocusStep extends Step { pin_age_days: number | null }   // null when not pinned
export interface FocusTaskGroup { task: TaskSummary; breadcrumb: Breadcrumb; steps: FocusStep[] }
export interface FocusRoutineGroup {
  /** Null for routines whose parent was removed outside the API. */
  parent: (Crumb & { status: GoalStatus | ProjectStatus }) | null;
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
    routines: Array<{ kind: 'routine'; key: ItemKey; name: string; scheduled_today: boolean; week: TickRecord[] }>;   // this week's records
    coming_up: Array<Step & { task: { kind: 'task'; key: ItemKey; name: string } }>;
  };
}

// ---------- GET /api/board ----------
export type BoardColumnId = 'todo' | 'in_progress' | 'paused_blocked' | 'done_cancelled';
export type BoardItem =
  | { kind: 'project'; project: { kind: 'project'; key: ItemKey; name: string; status: ProjectStatus; labels: string[]; spaces: string[]; effective_spaces: string[] }; breadcrumb: Breadcrumb; tasks: TaskSummary[] }
  | { kind: 'task'; task: TaskSummary; breadcrumb: Breadcrumb };
export interface Board {
  today: DateStr;
  columns: Array<{ id: BoardColumnId; task_count: number; items: BoardItem[] }>;   // always 4, in this order
}

// ---------- GET /api/backlog ----------
export interface BacklogItem { kind: 'project' | 'task'; key: ItemKey; name: string; status: ProjectStatus | TaskStatus; pinned: boolean; breadcrumb: Breadcrumb; labels: string[]; spaces: string[]; effective_spaces: string[] }
export interface Backlog {
  general: BacklogItem[];
  lists: Array<BacklogList & { items: BacklogItem[] }>;
}

// ---------- goals ----------
export interface GoalRow {
  kind: 'goal'; key: ItemKey; name: string; status: GoalStatus; pinned: boolean; labels: string[];
  spaces: string[]; effective_spaces: string[];
  progress: Progress;
  contents: { projects: number; routines: number; tasks: number };
  pinned_projects: Array<{ kind: 'project'; key: ItemKey; name: string }>;
  last_activity: Timestamp;
}
/** GET /api/labels and GET /api/spaces: names in use, best match first. */
export interface LabelOption { name: string; count: number }

/** Effective spaces are an item's own plus every ancestor's; `inherited_spaces` names the nearest ancestor setting each. */
export interface InheritedSpace { name: string; from: Crumb }
export interface SpacesDetail { effective_spaces: string[]; inherited_spaces: InheritedSpace[] }

/** `no_goal`: projects without a parent. */
export interface GoalsPage { groups: Array<{ status: GoalStatus; goals: GoalRow[] }>; no_goal: ProjectSummary[] }
export interface GoalDetail extends Goal, SpacesDetail { breadcrumb: Breadcrumb; progress: Progress; children: TreeNode[]; links: Link[] }

// ---------- projects / tasks ----------
export interface ProjectDetail extends Project, SpacesDetail {
  breadcrumb: Breadcrumb; progress: Progress; pinned_step_count: number; children: TreeNode[]; links: Link[];
}
export interface TaskDetail extends Task, SpacesDetail {
  breadcrumb: Breadcrumb; progress: Progress; pinned_step_count: number; steps: Step[]; links: Link[];
}

// ---------- links: GET via the detail pages, POST /api/links, DELETE /api/links/{id} ----------
/** Any two tickets can be linked; `from` and `to` are keys. */
/** `type` and `label` read from the side whose detail page lists the link (see linkTypes in components/links). */
export interface Link {
  id: Uuid; type: string; label: string;
  item: { kind: TicketKind; key: ItemKey; name: string; status: GoalStatus | ProjectStatus | TaskStatus | RoutineStatus };
}
export interface CreateLink { type: string; from: ItemKey; to: ItemKey }

// ---------- routines ----------
export interface RoutineRow extends RoutineSummary { breadcrumb: Breadcrumb; week: TickRecord[] }   // this week's records
export interface RoutinesPage { today: DateStr; groups: Array<{ status: RoutineStatus; routines: RoutineRow[] }> }
export interface RoutineDetail extends Routine, SpacesDetail {
  breadcrumb: Breadcrumb;
  schedule_text: string;
  scheduled_today: boolean;
  streak: number;
  success_rate: number | null;     // 0..1, null when there were no checks or failures
  done_5w: Progress;               // successes / (successes + failures) over the 35-day window
  days: TickRecord[];              // records in the five weeks ending this week
  links: Link[];
}
```

## Endpoints

### Page reads

| Method | Path | Response |
|---|---|---|
| GET | `/api/sidebar` | `Sidebar` |
| GET | `/api/focus?env=<uuid>&show_done=<bool>` | `Focus` (both params optional, `show_done` defaults to `false`) |
| GET | `/api/board?pinned=<bool>&goals=G-1,G-4&space=<name>` | `Board` (all params optional; `space` keeps tasks whose effective spaces include it) |
| GET | `/api/backlog?space=<name>` | `Backlog` (`space` optional, filters rows by effective space) |
| GET | `/api/items` | `BacklogItem[]` for every task and project, including closed items, ordered by most recently updated. The All items page filters this response locally. |
| GET | `/api/goals` | `GoalsPage` |
| GET | `/api/tickets/:key` | `GoalDetail`, `ProjectDetail`, `TaskDetail` or `RoutineDetail`, by the ticket's kind |
| GET | `/api/parents?q=<text>&kinds=goal,project,task&exclude=<key>&limit=20` | `Parents` (all params optional) |
| GET | `/api/projects` | `ProjectOption[]` (all projects, ordered by breadcrumb then name) |
| GET | `/api/tasks/search?q=<text>` | `TaskOption[]` |
| GET | `/api/labels?q=<text>&limit=20` | `LabelOption[]` (both params optional) |
| GET | `/api/spaces?q=<text>&limit=20` | `LabelOption[]`: spaces, ranked like labels; `count` is tickets that set the space themselves |
| GET | `/api/routines` | `RoutinesPage` |
| GET | `/api/environments` | `Environment[]` (by id) |
| GET | `/api/tickets/:key/comments` | `Comment[]`, newest first |

`/api/tasks/search`: open tasks (not done or cancelled) whose name contains `q` (case-insensitive `LIKE`), or whose key `q` is (see Ticket keys), that task first. An empty `q` returns the most recently updated open tasks. The limit is 20, ordered by `updated_at` desc.

`/api/labels`: labels attached to at least one ticket whose name contains `q` (case-insensitive). Name prefix matches come first, then higher usage `count`, then name. `limit` defaults to 20.

### Writes

| Method | Path | Body | Response |
|---|---|---|---|
| POST | `/api/tickets` | `{kind: TicketKind}` plus `CreateGoal`, `CreateProject`, `CreateTask` or `CreateRoutine` | `Goal`, `Project`, `Task` or `Routine` |
| PATCH | `/api/tickets/:key` | `UpdateGoal`, `UpdateProject`, `UpdateTask` or `UpdateRoutine`, by the ticket's kind | the updated entity |
| DELETE | `/api/tickets/:key` | | 204 or 409 (see below) |
| POST | `/api/tickets/:key/steps` | `CreateStep` | `Step` (appended: `position = max + 1`; 400 unless the ticket is a task) |
| PUT | `/api/tickets/:key/steps/order` | `ReorderSteps` | 204 (sets `position` 0..n-1; 400 unless the ids are exactly the task's steps) |
| PUT | `/api/tickets/:key/children/order` | `ReorderChildren` | 204 (sets the children's `position` 0..n-1; 400 unless the keys are exactly the goal's or project's direct children) |
| PATCH | `/api/steps/:id` | `UpdateStep` | `Step` |
| DELETE | `/api/steps/:id` | | 204 |
| PUT | `/api/tickets/:key/ticks/:date` | `SetTick` | `DayTick` (see below) |
| DELETE | `/api/tickets/:key/ticks/:date` | | `DayTick` (the effective value after deletion) |
| POST | `/api/tickets/:key/comments` | `CreateComment` | `Comment` |
| PATCH | `/api/comments/:id` | `UpdateComment` | `Comment` |
| DELETE | `/api/comments/:id` | | 204 |
| POST | `/api/environments` | `CreateEnvironment` | `Environment` |
| PATCH | `/api/environments/:id` | `UpdateEnvironment` | `Environment` |
| DELETE | `/api/environments/:id` | | 204 (removes this environment from every step) |
| POST | `/api/backlog/lists` | `CreateBacklogList` | `BacklogList` (`position = max + 1`) |
| PATCH | `/api/backlog/lists/:id` | `UpdateBacklogList` | `BacklogList` |
| DELETE | `/api/backlog/lists/:id` | | 204 (see below) |
| POST | `/api/backlog/move` | `BacklogMove` | 204 |
| GET | `/api/links/targets?q=<text>&limit=20` | | `Parents` (all params optional) |
| POST | `/api/links` | `CreateLink` | `Link` as `from` reads it (see Links) |
| DELETE | `/api/links/:id` | | 204 |

Create defaults: goal `backlog`, project `backlog`, task `backlog` with no parent (`todo` if created pinned), step `todo`, routine `building` with `weekdays` all 7, `every_n_weeks` 1, `anchor_date` today. The server generates every id as a UUIDv7.

**Task environment appearance.** REST returns `icon` and `color` for each environment, including environments in the sidebar. The optional `icon` field stores a Phosphor icon name and must match `^[A-Z][A-Za-z0-9]{1,40}$` or be `null`. The client checks whether the icon exists. The optional `color` field accepts `orange`, `blue`, `teal`, `violet`, `slate`, `amber`, `rose`, `green` or `null`. Both default to `null` on create. On PATCH, omit a field to retain it or send `null` to restore its default. The web app uses a MapPin icon and a muted tone for the respective defaults.

**Ticket deletes.** A ticket with children can be deleted only after they have been moved or deleted, whatever its kind. REST returns `409` with an error such as `{"error":"G-3 has 2 projects, 3 tasks, 1 routine; move or delete them first"}`. Deleting a ticket also deletes what it owns: its comments, labels, spaces and links, a task's steps and their environment assignments, and a routine's schedule and ticks. Deleting a step also deletes its environment assignments. A child whose parent is removed some other way keeps its row with `parent_id = NULL` (the foreign key is `ON DELETE SET NULL`).

**Step moves.** PATCH a step with a different `task_key` to append it to the destination task.

**Ticks.** `PUT` accepts `success`, `fail` and `skip` for any past date or today. `success` and `fail` upsert a record with `ticked_at = now`. `skip` and `DELETE` both remove the record. Both return the resulting `DayTick`. Future dates and tickets that aren't routines return `400`. The calendar cycles success → fail → skip.

**Backlog move.** PATCH a project or task with `backlog_list_id` to append it to a different list. Use `null` for general. To choose a position, use `POST /api/backlog/move`. In one transaction: set the item's `backlog_list_id = list_id`, take the target list's visible items (see the membership rule) in display order without the moved item, insert the item at `index` (clamped), and rewrite `backlog_position = 0..n-1` for all of them. Undo is another move back to the old list and index, which the client remembers.

**Delete list.** In one transaction: set `backlog_list_id = NULL, backlog_position = NULL` on its projects and tasks (they move to the end of the general list), then delete the list.

**Frontend notes.** After any write, invalidate the TanStack Query cache broadly (`sidebar`, the current page, the detail). There's no need to patch caches by hand. The last task used by the New step dialog lives in `localStorage`.

## Derived logic

Data is small. The simplest correct implementation loads the relevant rows, such as all tickets for breadcrumbs, and computes in Rust. There's no need for clever SQL.

### Basics

- **Open**: goal or project or task status not in (`done`, `cancelled`). An open step has status `todo` or `wip`.
- **Breadcrumb** of a ticket: walk the parents up to the root and list them root first, excluding the ticket. A ticket with no parent has `[]`.
- **Root goal** of a project, task or routine is `breadcrumb[0]` when it is a goal crumb. A parentless task has none.
- **Descendants** of a goal or project: every ticket reachable through `parent_id`, including nested projects at any depth.

- **Step environments**: `environment_ids` is a distinct list of environment ids, in the environments' own order. On create, omission defaults to `[]`. On PATCH, omit the field to keep the current set or send an array to replace it. Send `[]` to clear the set. Task summaries carry the union of the environments of the task's open steps.

### Ticket keys

- Every ticket has a human-readable `key` such as `G-1`, `P-2`, `T-3` or `R-4`. The API names tickets only by key: routes, request bodies, responses and MCP tool arguments. The primary key is a UUIDv7 that the API doesn't expose for tickets.
- One number sequence (`key_sequences`) is shared by all four kinds, so the number alone is unique. Only the number is stored; the prefix comes from the kind: `G` goal, `P` project, `T` task, `R` routine. The number stays with the ticket, so a future kind change keeps it and changes only the prefix.
- A new ticket takes the next number. A number is never reused, even after its ticket is deleted. Migration `0011` gave routines numbers after the existing goals, projects and tasks, in creation order.
- **Lookup** goes by the number: a key is a `G`, `P`, `T` or `R` prefix in any case, `-`, then digits. The prefix is not checked against the kind, so `p-3` finds the task `T-3`; responses always carry the current key. Where a kind matters, such as a parent or a tick, the found ticket's kind is checked instead.

### Labels

- Tickets carry `labels: string[]`, ordered by name case-insensitively. Steps have none.
- Create and PATCH take `labels: string[]`, which replaces the whole set. Omit it to keep the set and send `[]` to clear it.
- Normalization (shared by REST and MCP): trim each label and join inner whitespace runs with `-` (`"deep work"` → `"deep-work"`). Empty labels return `labels must not be empty`, and labels longer than 50 characters return `labels must be at most 50 characters`. Duplicates are dropped case-insensitively, keeping the first.
- Labels match case-insensitively everywhere. An existing label keeps the casing it was first created with, so sending `"HEALTH"` links to an existing `"health"`.
- There is no label management. A label is created on first use and deleted by the write that removes its last link. Deleting a ticket removes its links.

### Spaces

- A space is a scope such as `homelab`, `household` or `android-launcher`, for narrowing searches and pages. Tickets carry their own `spaces: string[]`, stored in `spaces` and `ticket_spaces`, with exactly the label rules above: same normalization (errors say `spaces …`), case-insensitive matching with the first casing kept, replace-the-whole-set writes, created on first use and deleted with their last link.
- **Inheritance is a union.** An item's `effective_spaces` are its own spaces plus those of every ancestor (task → parent projects → goal), sorted case-insensitively. A task tagged `android` under a `homelab` goal is in `{android, homelab}`. A child can add spaces but cannot remove inherited ones. Steps and comments have no spaces of their own and use their ticket's effective set.
- Every detail returns `spaces`, `effective_spaces` and `inherited_spaces` (each inherited name with the nearest ancestor crumb that sets it). Board cards, Backlog rows, All items rows, Goals rows, routine rows and tree children return `spaces` and `effective_spaces`.
- Filters take one space name, match it case-insensitively against the effective set, and are optional everywhere: `/api/board` and `/api/backlog` take `space`, and so do the MCP tools `search`, `get_outline`, `search_tasks` and `get_backlog`.

### Parent search

- `q` defaults to an empty string. Match a case-insensitive substring in the ticket's name or path. A `q` that is a key (see Ticket keys) also matches the goal or project with that number, ranked first.
- `kinds` defaults to `goal,project`. Pass a comma-separated subset of `goal`, `project` and `task`. Tasks get the same `path` as projects. `exclude` takes a key and removes that ticket and all its descendants.
- `path` joins ancestor names root first with ` › `, excluding the ticket itself. Goals without a parent have an empty path.
- Name prefix matches come first, then goals before projects before tasks, then case-insensitive name, with key number breaking ties. For an empty query, all names qualify as prefix matches. Return the first `limit` tickets (default 20).

### Links

- The link picker searches `/api/links/targets` for goals, projects, tasks and routines by name, path or ticket key. It uses the parent search ranking, with routines after tasks, and defaults to 20 results. Unlike task search, link targets include tickets in every status, including done and cancelled.

- A link joins any two tickets. `type` is read from the `from` side: `blocks` (inverse `blocked_by`), `depends_on` (inverse `required_by`) or the symmetric `relates_to`. The registry is `links::TYPES` on the server and `linkTypes` in the web.
- `CreateLink` is `{type, from, to}` with two keys, and accepts all five names. An inverse name is stored as its counterpart with `from` and `to` swapped, and `relates_to` stores the smaller ticket id first. Creating a link that exists returns the existing one, so A–B and B–A can't both exist.
- Errors: an unknown type or a link from a ticket to itself is `400` (`A ticket cannot link to itself`). An unknown key is `404`.
- Every detail includes `links: Link[]`, ordered by type (`blocks`, `blocked_by`, `depends_on`, `required_by`, `relates_to`) and then creation. `type` and `label` read from the side whose detail lists the link, such as `blocked_by` and `is blocked by`.
- Deleting a ticket deletes its links in both directions through the foreign keys.

### Progress

- **Task progress**: `done` = steps with status `done` or `skip`, and `total` = all steps.
- **Goal / project progress**: over descendant tasks with status ≠ `cancelled`: `done` = those with status `done`, and `total` = their count. With no tasks it is `{0, 0}`.
- **Goal contents**: counts of descendant projects, routines and tasks at any depth, with every status.
- **Goal last activity**: the max of `updated_at` over the goal, its descendant tickets and their steps, and `ticked_at` of its descendant routines' ticks.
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
- **Routines today**: routines with `status = building`, `pinned`, and `scheduled(r, today)`, whatever their tick (a ticked one shows "undo"). Order them by `time` (nulls last), then by key number. Group them by direct parent in order of first appearance. A routine without a parent (possible only after a parent was removed outside the API) goes in a group with `parent: null`.
- **counts** (after the env filter, ignoring `show_done`): `overdue` = open Due steps with `due < today`, `due_today` = open Due steps with `due == today`, `routines` = the number of routines today, and `pinned` = open steps in Pinned.
- **rail.routines**: routines with `status = building` and `pinned`, ordered by `time` (nulls last), then by key number, each with the current week.
- **rail.coming_up**: open steps with `today < due <= today + 30`, after the env filter, ordered by `due` then by step id.

### Sidebar

- `counts.focus` = open Due steps + open Pinned steps (no env filter) + routines today whose today value is `pending`.
- `counts.board` = pinned open tasks. `counts.goals` = open goals. `counts.routines` = routines with status `building`. `counts.backlog` = all backlog items (general plus lists).
- **pinned**: every goal that is pinned **or** has a pinned descendant project. `goal.pinned` tells the UI whether to mute it. `projects` is the pinned descendant projects of that goal, flat, ordered by `pinned_at`. Goals are ordered by key number.
- **environments[].count**: the number of steps in Due ∪ Pinned (open, no env filter) with that environment. A step contributes once to each of its environments.

### Board

- `pinned=true` (the default) includes only pinned tasks. `pinned=false` includes all tasks subject to the column and goal rules.
- `goals` is a comma-separated list of goal keys, such as `G-1,G-4`. With a nonempty list, include tasks whose goal is in the list, including tasks nested under any number of projects. Omit `goals` or pass an empty value to include all goals and tasks without a goal.
- Columns: `todo` ← backlog + todo (a pinned task is normally past backlog), `in_progress` ← in_progress, `paused_blocked` ← paused + blocked, and `done_cancelled` ← done + cancelled with `local_date(updated_at) >= today − 6` (the last 7 days, today included).
- A task whose **direct** parent is a project goes into a `project` item for that project. A project shows up in every column where at least one of its tasks matches the filters. Its `breadcrumb` is the project's own breadcrumb. Every other task is a `task` item with the task's breadcrumb.
- Ordering: tasks by `pinned_at` ascending (null first), then by key number. A project item sits where its first task would sit.
- `task_count` counts tasks, not items.
- Dropping a card on a column is a client-side `PATCH /api/tickets/:key {status}` using the column's first status (`todo`, `in_progress`, `paused`, `done`).

### Backlog membership

- Members are projects and tasks whose own status is `backlog` (any parent, or none). An item that leaves `backlog` keeps its `backlog_list_id` and `backlog_position`, so it returns to the same place if set back.
- An item with `backlog_list_id = NULL` is in `general`. Otherwise it is in that list.
- Order within a list: `backlog_position` ascending, with `NULL` last, then `created_at` ascending. Projects and tasks share one ordering.
- Lists are ordered by `position`, then by id. A newly created project or task lands at the end of the general list (or of `backlog_list_id` for a project or task created from a list).

### Goals and routines pages

- `GoalsPage.groups` has only non-empty groups, in the order `in_progress, formalized, backlog, paused, blocked, done, cancelled`, with goals by key number inside each group. `GoalsPage.no_goal` lists projects without a parent by key number, with their progress; their subtrees count toward no goal.
- `RoutinesPage.groups` has only non-empty groups, in the order `building, backlog, paused, accomplished, failed`, with routines by key number inside each group.
- `TreeNode` children, as on the goal and project detail pages, are in their manual order. A goal's or project's direct children share one `position` space per parent (ties: key number); each level is ordered independently. A new child, and a ticket moved to a new parent, goes to the end (`max + 1`). Tasks without a parent ignore `position`. `position` is not part of any response. A project node includes its full subtree.

## MCP tools

The MCP endpoint is `/mcp` over stateless streamable HTTP, supporting only protocol version `2026-07-28`. Requests require the `MCP-Protocol-Version` and `Mcp-Method` headers and protocol version, client capabilities and client info in `_meta`; `tools/call` also requires the tool name in `Mcp-Name`. There is no initialize handshake or session. Responses use JSON. GET and DELETE are not supported. Tools share validation and mutations with REST. Results are JSON in text content, except `get_outline` and `get_hierarchy`, which return plain text. Tool errors set `isError: true` and carry the error message in text content.

Tools declare read-only, additive, in-place modification, or destructive annotations; all are limited to the local database.

| Tool | Arguments | Returns |
|---|---|---|
| `get_version` | | `{version: string}` |
| `get_focus` | `env_id?: Uuid, show_done?: boolean, compact?: boolean` | Compact Focus by default. Pass `compact: false` for full `Focus`. |
| `get_backlog` | `space?: string` | `Backlog` (projects and tasks in `backlog` status), only rows in `space` when given |
| `list_goals` | | `GoalsPage` |
| `list_routines` | | `RoutinesPage` |
| `list_environments` | | `{id: Uuid, name: string}[]` |
| `list_spaces` | | `{name, count, inherited_count}[]`, most used first: `count` is tickets that set the space themselves, `inherited_count` tickets that only inherit it |
| `get_item` | `key: ItemKey` | The matching detail type |
| `search_tasks` | `q: string, space?: string` | Up to 20 open tasks (in `space` when given), most recently updated first. An empty query matches all open tasks. |
| `search` | `query: string, kinds?: SearchKind[], limit?: number (1–50, default 10), min_score?: number (default 0.35), include_done?: boolean, space?: string` | `SearchHit[]`, best first. See "Semantic search" below. |
| `get_outline` | `include_done?: boolean, steps?: boolean, root?: ItemKey, space?: string` | Text outline of the whole hierarchy or of `root`'s subtree. |
| `get_hierarchy` | `key: ItemKey`, or `id: Uuid` of a step or comment | Text: the ancestor chain from the root down to the row. |
| `create_goal` | `CreateGoal` | `Goal` |
| `create_project` | `CreateProject` | `Project` |
| `create_task` | `CreateTask` | `Task` |
| `create_routine` | `CreateRoutine` | `Routine` |
| `add_step` | `task_key: ItemKey` + `CreateStep` | `Step` |
| `add_steps` | `task_key: ItemKey, steps: CreateStep[]` | `Step[]` in input order. The batch is atomic. |
| `update_goal` | `key: ItemKey` + `UpdateGoal` | `Goal` |
| `update_project` | `key: ItemKey` + `UpdateProject` | `Project` |
| `update_task` | `key: ItemKey` + `UpdateTask` | `Task` |
| `update_routine` | `key: ItemKey` + `UpdateRoutine` | `Routine` |
| `update_step` | `id: Uuid` + `UpdateStep` | `Step` |
| `list_comments` | `key: ItemKey` | `Comment[]`, newest first |
| `add_comment` | `key: ItemKey, body: string` | `Comment` |
| `edit_comment` | `id: Uuid, body: string` | `Comment` |
| `delete_comment` | `id: Uuid` | `{id, deleted: true}` |
| `delete_item` | `key: ItemKey` | `{key, deleted: true}` |
| `delete_step` | `id: Uuid` | `{id, deleted: true}` |
| `reorder_children` | `parent_key: ItemKey, keys: ItemKey[]` | `{children: [{kind, key, name}]}` in the new order. Same validation as REST. |
| `add_link` | `type: LinkType, from: ItemKey, to: ItemKey` | `Link` as `from` reads it. See Links. |
| `delete_link` | `id: Uuid` | `{id, deleted: true}` |
| `tick_routine` | `key: ItemKey, date?: DateStr, value: SetTick["value"]` | `{date: DateStr, value: EffectiveTick, streak: number}` |

On update, send fields directly alongside `key` or `id`. Each create and update tool advertises its own status enum in `tools/list`. Omit a field to retain its value. Use `null` to clear nullable fields. `parent` is a goal's or project's key, or `null` for a parentless ticket. Use YYYY-MM-DD for dates. Sending `environment_ids`, `labels` or `spaces` replaces the whole set. Send `[]` to clear it. Every create and update tool accepts `labels` and `spaces` with the REST normalization, and `deadline`, since tickets share those columns.

**Keys in tool arguments.** Every argument that names a ticket takes its key (see Ticket keys). The prefix is not checked, but the found ticket's kind must fit, or the tool errors, e.g. `G-1 is a goal, but update_task needs a task` or `T-2 is a task, but parent needs a goal or project`. An unknown key errors with `T-99 not found`. The CLI mirrors the arguments as `--key`, `--task-key`, `--parent-key`, `--keys`, `--from` and `--to`.

MCP and CLI environment objects contain only `id` and `name`.

Compact Focus has exactly `due`, `routines` and `pinned`. Due and pinned groups have `task: {kind, key, name, status, deadline}` and `steps: [{id, text, status, due}]`. Routine groups have `parent: {kind, key, name, status} | null` and `routines: [{kind, key, name, status, today}]`, where `today` is an `EffectiveTick` value.

**Routine days are runs in MCP.** Wherever REST returns `TickRecord[]` (`RoutineDetail.days`, `RoutineRow.week`, the full Focus `rail.routines[].week`), MCP returns runs of consecutive dates with the same value instead: `Array<{ from: DateStr; to: DateStr; value: 'success' | 'fail' }>`, oldest first, with `from == to` for a single day. Gaps between runs are skipped days. Runs never include future dates. There is no `ticked_at` and no separate today field: today is in a run if it has a record; otherwise it is pending when `scheduled_today` is true, else skipped.

Tick dates default to today. Use `success` or `fail` to store a result and `skip` to delete it. `value` is the effective value for the requested date after the write, in the same transaction as the returned streak.

`delete_item` follows the ticket deletion rules above. For a ticket with children, it returns a tool error with the same message as REST.

### Outline and hierarchy text

`get_outline` and `get_hierarchy` need no model; they read the main database. Lines are indented two spaces per level. A ticket line reads `<key> <name> [status]`, such as `T-19 Register for telc [todo]`. Routines add their schedule: `R-4 Lessons with the tutor (Tue, Thu) [building]`. Steps read `S <id> <text> [status]`.

`get_outline` lists goals by key number, each followed by its children in their manual order (the order of `get_item` children), then a `No goal` line with the parentless projects (by key number, each with its subtree) and then the parentless tasks and routines (by position) indented under it. The line is left out when nothing is under it. `steps: true` adds each task's steps in their order. Unless `include_done` is true, closed tickets are hidden together with their subtrees. Closed means done, cancelled or accomplished, and for steps done or skip. `root` always shows the root line itself. A missing root is a tool error such as `T-9 not found`.

`space` keeps only subtrees in that effective space. A ticket that sets the space keeps its whole subtree, since everything under it inherits the space. An ancestor outside the space stays as a context line ending in ` (outside space)` when something below it sets the space, and everything else is left out; so is the `No goal` line when nothing under it matches. With `root`, a root that already inherits the space shows its whole subtree. For example, `space: "android"`:

```
G-3 Homelab [in_progress] (outside space)
  P-9 Android launcher [todo]
    T-21 Icon pack [todo]
```

`get_hierarchy` returns the chain from the root (a parentless ticket) down to the row, at increasing depth, so nested projects show at every level. A step's chain ends with its task, then the step line. For a comment the chain is its ticket's, followed by `C <id> comment: <first 80 characters of the body>`. An unknown key or id is a tool error such as `T-999 not found`.

### Semantic search

`SearchKind` is `goal`, `project`, `task`, `routine`, `step` or `comment`.

```ts
type PathItem = { kind: TicketKind; key: ItemKey; name: string };
type SearchHit = {
  kind: SearchKind;
  key?: ItemKey;     // tickets
  id?: Uuid;         // steps and comments
  exact?: true;      // the query named this item's key
  name?: string;     // goals, projects, tasks, routines
  text?: string;     // steps and comments; at most 160 characters, whitespace collapsed
  status?: string;   // everything except comments
  parent?: PathItem; // comments only: the ticket the comment belongs to
  path: PathItem[];  // ancestors from the root (a parentless ticket) down to the direct parent (for comments, the parent's ancestors)
  spaces: string[];  // effective spaces: the hit's own plus every ancestor's
  score: number;     // cosine similarity, 3 decimals; 1 for exact key hits
};
```

**Keys in the query.** Every key in the query (such as `T-3` in `"what's left on T-3?"`, any case, see Ticket keys) that names an existing ticket comes first, in query order, as a hit with `exact: true` and score 1. Exact hits ignore `kinds`, `space`, `include_done` and `min_score`, since the query names the item; semantic hits follow without repeating them. Keys resolve from the main database, so while semantic search is disabled or warming up a query with a known key returns only its exact hits instead of the error below.

Ranking is pure semantic cosine similarity. There is no keyword fusion. The model is EmbeddingGemma 300M (fastembed `EmbeddingGemma300MQ4`, 4-bit ONNX, 768 dimensions, CPU). It is multilingual, so a German query finds English items. Documents use the prompt `title: none | text: …` and queries use `task: search result | query: …`. Inputs are truncated to 2048 tokens. Each goal, project, task, routine, step and comment is one document. Its text names the kind and includes the ancestor names, the labels, the effective spaces and the description, e.g. `Task: Register for the telc B1 exam. In: Get citizenship › Pass telc B1 test. Labels: paperwork. Spaces: paperwork. …`. A step's path ends with its task, and a comment's path ends with its ticket.

Search keeps hits whose unrounded cosine score is at least **0.35** by default. This cutoff was calibrated on English, German and paraphrased queries against the demo data. `min_score` overrides the cutoff and is clamped to 0–1. Use `min_score: 0` (CLI `--min-score 0`) to get raw ranked matches. `limit` caps the number of hits after filtering. An empty array is valid. Use `get_outline` to browse.

Unless `include_done` is true, hits that are closed, or that sit under a closed ancestor, are dropped. Closed has the same meaning as in the outline. `kinds` restricts the kinds returned, and `space` keeps hits whose effective spaces include it (case-insensitive). Both filter after scoring over every stored vector, so `limit` still fills. Hits for items deleted since the last index sync are dropped too.

Search is disabled unless the server runs with `GOALIATH_ACCEPT_GEMMA_TERMS=true`. Without it, `search` returns the tool error `Semantic search is disabled: set GOALIATH_ACCEPT_GEMMA_TERMS=true to accept the Gemma terms (https://ai.google.dev/gemma/terms) and enable it.` When enabled, a background task downloads the model on first start, then loads it and indexes. Until the first full sync finishes, `search` returns an error instead of partial results: `Semantic search is warming up: the model is downloading or loading. Try again shortly.` or `Semantic search index is warming up (N/M documents). Try again shortly.` If loading fails, the error is `Semantic search is unavailable: <reason>`.

Vectors live in a separate cache file, `embeddings.db`, with a `docs(kind, id, hash, vector)` table. Ranking is a brute-force `vec_distance_cosine` scan using sqlite-vec. The main database has no search tables. Deleting the cache file is always safe, because the next start rebuilds it, and a schema or model version change rebuilds it too. After any commit to the main database (detected through `PRAGMA data_version`, polled every 1.5 s), a background sync re-embeds only the documents whose text hash changed, which includes descendants whose ancestor was renamed. It also deletes vectors for removed items. Writes never wait for embedding.
