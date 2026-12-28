# Goaliath API contract

The source of truth for the server (`apps/server`) and the web app (`apps/web`). `docs/SPEC.md` describes the product, and this file defines the wire format and the derived logic. The schema lives in `apps/server/migrations/`.

## Conventions

- REST endpoints are under `/api`. Requests and responses use JSON with `snake_case` keys. There is no auth.
- **Tickets** are goals, tasks and routines. They share one table, belong to a realm and are named by key (`:key` below, such as `LIFE-3`; see Realms and Ticket keys). Steps, comments, links, environments and backlog lists are named by a lowercase UUIDv7 (`:id` below). Paths use `:key` and `:id` for readability. In Axum 0.8, write them as `{key}` and `{id}`.
- **Dates** are `"YYYY-MM-DD"` strings. **Timestamps** are RFC3339 UTC strings with second precision (`"2026-12-07T09:12:00Z"`). The frontend formats timestamps in the browser's local time.
- **Today** is the server's local date (`chrono::Local::now().date_naive()`, driven by the `TZ` env var). Every page response that needs it includes `today`, and the frontend must use that value, not the browser's clock, for "overdue", "today", "Tue 8" and similar labels.
- **Create** (`POST`) returns the created entity with `201`. **Update** (`PATCH`) returns the updated entity with `200`. A successful **Delete** returns `204`.
- **PATCH semantics**: an absent key leaves the field unchanged, and `null` clears a nullable field. (In Rust, use `Option<Option<T>>` with `#[serde(default, with = "::serde_with::rust::double_option")]` or an equivalent.)
- **Pinning**: send `pinned: true|false`. The server sets `pinned_at = now` when the value goes from false to true and sets it to `null` when it goes to false. Clients never send `pinned_at`. Pinning a task whose status is `backlog` also sets its status to `todo`; unpinning leaves the status alone.
- `updated_at` is bumped by the server on every PATCH of that row.
- **Parent** is written as the parent's key (`"parent": "LIFE-2"`) and read as `ParentRef = {kind: "goal" | "task", key}`. `null` means no parent. A goal's parent is a goal. A task's parent is a goal or a task. A routine's parent is a goal or a task, and routines need one on create. Tasks nest to any depth, and a ticket can't become its own ancestor (`400`), directly or through its descendants. A parent and its child are always in the same realm (`409` otherwise; see Realms). Goals may have a parent in the API, but the web app doesn't offer one.
- **Errors** use the HTTP status code (`400` for validation, `404` for unknown keys or ids, `409` for refused deletes and cross-realm moves, `500` for server failures) and the body `{"error": "human readable message"}`. Missing or mistyped inputs report the field, for example `name is required` or `parent must be a key such as LIFE-2`. Invalid enum values include the allowed values for that ticket kind. An unknown key reports the key, for example `LIFE-99 not found`. A ticket path with something other than a key, such as the old `/api/tickets/42`, returns `400` with `Invalid key '42'; expected a realm prefix and a number such as LIFE-12`. An unknown step, comment or other row reports its kind and id, for example `step 01a2… not found`.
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
export type TaskStatus = 'backlog' | 'todo' | 'in_progress' | 'paused' | 'blocked' | 'done' | 'cancelled';
export type StepStatus = 'todo' | 'wip' | 'done' | 'skip';
export type RoutineStatus = 'backlog' | 'paused' | 'building' | 'accomplished' | 'failed';

/** Stored tick values. */
export type TickValue = 'success' | 'fail' | 'skip';
export type EffectiveTick = TickValue | 'pending' | 'future';

/** ISO weekday: 1 = Mon ... 7 = Sun. */
export type Weekday = 1 | 2 | 3 | 4 | 5 | 6 | 7;

/** Goals, tasks and routines are tickets. */
export type TicketKind = 'goal' | 'task' | 'routine';
export type ParentKind = 'goal' | 'task';

/** A ticket's key: its realm's prefix and a number from that realm's sequence, such as "LIFE-31" or "HMLB-5". The API names tickets by key (see Ticket keys). */
export type ItemKey = string;

/** A realm's key prefix: 1 to 10 capital letters, never G, T, R or P. */
export type RealmPrefix = string;
export type RealmColor = 'lavender' | 'blue' | 'green' | 'amber' | 'red' | 'teal' | 'pink' | 'slate';
/** GET /api/realms lists them by `position`. A ticket's realm is its prefix. */
export interface Realm { prefix: RealmPrefix; name: string; color: RealmColor; position: number; ticket_count: number }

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
  kind: 'goal'; key: ItemKey; realm: RealmPrefix; name: string; description: string; status: GoalStatus; parent: ParentRef | null; labels: string[]; spaces: string[];
  pinned: boolean; pinned_at: Timestamp | null; created_at: Timestamp; updated_at: Timestamp;
}
export interface Task {
  kind: 'task'; key: ItemKey; realm: RealmPrefix; name: string; description: string; status: TaskStatus; parent: ParentRef | null;
  deadline: DateStr | null; labels: string[]; spaces: string[];
  pinned: boolean; pinned_at: Timestamp | null; created_at: Timestamp; updated_at: Timestamp;
}
export interface Step {
  id: Uuid; task_key: ItemKey; text: string; status: StepStatus; due: DateStr | null;
  environment_ids: Uuid[]; position: number;
  pinned: boolean; pinned_at: Timestamp | null; created_at: Timestamp; updated_at: Timestamp;
}
export interface Routine {
  kind: 'routine'; key: ItemKey; realm: RealmPrefix; name: string; description: string; status: RoutineStatus;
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
export interface BacklogList { id: Uuid; realm: RealmPrefix; name: string; position: number }

/** A stored routine tick. Lists hold only these: a missing past date is skip, and today without one is pending when `scheduled_today`. */
export interface TickRecord { date: DateStr; value: 'success' | 'fail'; ticked_at: Timestamp }
/** The effective value of one day, as returned by the tick endpoints. `ticked_at` is null without a stored tick. */
export interface DayTick { date: DateStr; value: EffectiveTick; ticked_at: Timestamp | null }

// ---------- request bodies ----------
/** `labels` and `spaces` (own spaces) replace the whole set (see Labels below). `parent` is a goal's key for a goal, and a goal's or task's key otherwise.
 * `realm` is required without a parent; a child always takes its parent's realm. On update it moves a top-level ticket and its whole tree (see Realms). */
export interface CreateGoal { name: string; parent?: ItemKey | null; realm?: RealmPrefix; description?: string; status?: GoalStatus; pinned?: boolean; labels?: string[]; spaces?: string[] }
export type UpdateGoal = Partial<CreateGoal>;

export interface CreateTask {
  name: string; parent?: ItemKey | null; realm?: RealmPrefix; description?: string; status?: TaskStatus;
  deadline?: DateStr | null; pinned?: boolean; labels?: string[]; spaces?: string[];
  backlog_list_id?: Uuid | null;   // create only: drop the new task into a backlog list (appended at the end)
}
export type UpdateTask = Partial<Omit<CreateTask, 'backlog_list_id'>>;

/** `environment_ids` on update replaces the whole set. */
export interface CreateStep { text: string; status?: StepStatus; due?: DateStr | null; environment_ids?: Uuid[]; pinned?: boolean }
/** `task_key` moves the step to another task. */
export type UpdateStep = Partial<CreateStep & { task_key: ItemKey }>;
export interface ReorderSteps { step_ids: Uuid[] }   // every step of the task, in the new order
export interface ReorderChildren { keys: ItemKey[] }   // every direct child of the goal or task, in the new order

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

export interface CreateBacklogList { name: string; realm: RealmPrefix }
export type UpdateBacklogList = Partial<{ name: string; position: number }>;
export interface BacklogMove {
  key: ItemKey;          // a task
  list_id: Uuid | null;   // null = the general Backlog
  index: number;        // 0-based index among the target list's visible items, after removing the moved item
  realm?: RealmPrefix;   // the realm the Backlog is filtered to, so the index counts the rows it shows
}

export interface CreateRealm { prefix: RealmPrefix; name: string; color?: RealmColor }
/** A new `prefix` gives every ticket in the realm a new key and retires the old prefix for good; `position` is the realm's new index. */
export type UpdateRealm = Partial<CreateRealm & { position: number }>;

// ---------- shared summaries ----------
export interface TaskSummary {
  kind: 'task'; key: ItemKey; name: string; status: TaskStatus; pinned: boolean; deadline: DateStr | null; labels: string[];
  spaces: string[]; effective_spaces: string[];
  progress: Progress;              // own steps done+skip plus child task units (see Progress)
  step_statuses: StepStatus[];     // in step order, for the segment bar
  comment_count: number;
  pinned_step_count: number;       // pinned steps with status todo|wip, in its whole subtree
  environment_ids: Uuid[];         // the environments of its open steps
  updated_at: Timestamp;
}
export interface RoutineSummary {
  kind: 'routine'; key: ItemKey; name: string; status: RoutineStatus; pinned: boolean;
  labels: string[]; spaces: string[]; effective_spaces: string[];
  schedule_text: string;           // "every day", "Mon, Wed, Sat", "every other Sat"
  time: string | null;
  scheduled_today: boolean;
  streak: number;
}

/** A task in a tree carries its own children. */
export type TreeNode =
  | ({ children: TreeNode[] } & TaskSummary)
  | RoutineSummary
  | (Pick<Goal, "kind" | "key" | "name" | "status" | "pinned" | "spaces"> & { progress: Progress; effective_spaces: string[] });

/** For pickers. */
export interface TaskOption { kind: 'task'; key: ItemKey; realm: RealmPrefix; name: string; status: TaskStatus; breadcrumb: Breadcrumb }

// ---------- GET /api/parents and GET /api/links/targets ----------
/** `exclude` is a key: that ticket and everything under it are left out. `realm` ranks that realm's tickets first; others still show. */
export interface ParentOption { kind: TicketKind; key: ItemKey; realm: RealmPrefix; name: string; path: string }
export interface Parents { items: ParentOption[] }

// ---------- GET /api/sidebar ----------
export interface Sidebar {
  today: DateStr;
  counts: { focus: number; board: number; goals: number; routines: number; backlog: number };
  /** Pinned goals. A pinned task is on the Board instead. */
  pinned: Array<{ kind: 'goal'; key: ItemKey; name: string; progress: Progress }>;
  environments: Array<Environment & { count: number }>;
}

// ---------- GET /api/focus ----------
export interface FocusStep extends Step { pin_age_days: number | null }   // null when not pinned
export interface FocusTaskGroup { task: TaskSummary; breadcrumb: Breadcrumb; steps: FocusStep[] }
export interface FocusRoutineGroup {
  /** Null for routines whose parent was removed outside the API. */
  parent: (Crumb & { status: GoalStatus | TaskStatus }) | null;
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
export interface BoardItem { kind: 'task'; task: TaskSummary; breadcrumb: Breadcrumb }
export interface Board {
  today: DateStr;
  columns: Array<{ id: BoardColumnId; task_count: number; items: BoardItem[] }>;   // always 4, in this order
}

// ---------- GET /api/backlog ----------
export interface BacklogItem { kind: 'task'; key: ItemKey; name: string; status: TaskStatus; pinned: boolean; breadcrumb: Breadcrumb; labels: string[]; spaces: string[]; effective_spaces: string[] }
export interface Backlog {
  general: BacklogItem[];
  lists: Array<BacklogList & { items: BacklogItem[] }>;
}

// ---------- goals ----------
export interface GoalRow {
  kind: 'goal'; key: ItemKey; name: string; status: GoalStatus; pinned: boolean; labels: string[];
  spaces: string[]; effective_spaces: string[];
  progress: Progress;
  contents: { routines: number; tasks: number };
  last_activity: Timestamp;
}
/** GET /api/labels and GET /api/spaces: names in use, best match first. */
export interface LabelOption { name: string; count: number }

/** Effective spaces are an item's own plus every ancestor's; `inherited_spaces` names the nearest ancestor setting each. */
export interface InheritedSpace { name: string; from: Crumb }
export interface SpacesDetail { effective_spaces: string[]; inherited_spaces: InheritedSpace[] }

/** `no_goal`: top-level tasks that have child tasks. */
export interface GoalsPage { groups: Array<{ status: GoalStatus; goals: GoalRow[] }>; no_goal: TaskSummary[] }
export interface GoalDetail extends Goal, SpacesDetail { breadcrumb: Breadcrumb; progress: Progress; children: TreeNode[]; links: Link[] }

// ---------- tasks ----------
export interface TaskDetail extends Task, SpacesDetail {
  breadcrumb: Breadcrumb; progress: Progress; pinned_step_count: number; steps: Step[]; children: TreeNode[]; links: Link[];
}

// ---------- links: GET via the detail pages, POST /api/links, DELETE /api/links/{id} ----------
/** Any two tickets can be linked; `from` and `to` are keys. */
/** `type` and `label` read from the side whose detail page lists the link (see linkTypes in components/links). */
export interface Link {
  id: Uuid; type: string; label: string;
  item: { kind: TicketKind; key: ItemKey; name: string; status: GoalStatus | TaskStatus | RoutineStatus };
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
| GET | `/api/realms` | `Realm[]` by `position` |
| GET | `/api/sidebar?realm=<prefix>` | `Sidebar` |
| GET | `/api/focus?env=<uuid>&show_done=<bool>&realm=<prefix>` | `Focus` (all params optional, `show_done` defaults to `false`) |
| GET | `/api/board?pinned=<bool>&goals=LIFE-1,HMLB-4&space=<name>&realm=<prefix>` | `Board` (all params optional; `space` keeps tasks whose effective spaces include it) |
| GET | `/api/backlog?space=<name>&realm=<prefix>` | `Backlog` (both optional; `space` filters rows by effective space) |
| GET | `/api/items?realm=<prefix>` | `BacklogItem[]` for every task, including closed ones, ordered by most recently updated. The All items page filters this response locally. |
| GET | `/api/goals?realm=<prefix>` | `GoalsPage` |
| GET | `/api/tickets/:key` | `GoalDetail`, `TaskDetail` or `RoutineDetail`, by the ticket's kind |
| GET | `/api/parents?q=<text>&kinds=goal,task&exclude=<key>&limit=20&realm=<prefix>` | `Parents` (all params optional) |
| GET | `/api/tasks/search?q=<text>&realm=<prefix>` | `TaskOption[]` |
| GET | `/api/labels?q=<text>&limit=20` | `LabelOption[]` (both params optional) |
| GET | `/api/spaces?q=<text>&limit=20&realm=<prefix>` | `LabelOption[]`: spaces, ranked like labels; `count` is tickets that set the space themselves |
| GET | `/api/routines?realm=<prefix>` | `RoutinesPage` |
| GET | `/api/environments` | `Environment[]` (by id) |
| GET | `/api/tickets/:key/comments` | `Comment[]`, newest first |

**The realm filter.** Every list read above that takes `realm` (a prefix, any case) returns only that realm's tickets, lists and counts; without it, or with an empty value, it covers every realm. An unknown prefix is `404` (`realm XYZ not found`). Detail pages and `/api/tickets/:key/comments` need no filter, since the key names the realm. `/api/parents` and `/api/links/targets` rank the realm's tickets first instead of filtering (see Parent search). `/api/labels` is shared by every realm.

`/api/tasks/search`: open tasks (not done or cancelled) whose name contains `q` (case-insensitive `LIKE`), or whose key `q` is (see Ticket keys), that task first. An empty `q` returns the most recently updated open tasks. The limit is 20, ordered by `updated_at` desc.

`/api/labels`: labels attached to at least one ticket whose name contains `q` (case-insensitive). Name prefix matches come first, then higher usage `count`, then name. `limit` defaults to 20.

### Writes

| Method | Path | Body | Response |
|---|---|---|---|
| POST | `/api/tickets` | `{kind: TicketKind}` plus `CreateGoal`, `CreateTask` or `CreateRoutine` | `Goal`, `Task` or `Routine` |
| PATCH | `/api/tickets/:key` | `UpdateGoal`, `UpdateTask` or `UpdateRoutine`, by the ticket's kind | the updated entity |
| DELETE | `/api/tickets/:key` | | 204 or 409 (see below) |
| POST | `/api/tickets/:key/steps` | `CreateStep` | `Step` (appended: `position = max + 1`; 400 unless the ticket is a task) |
| PUT | `/api/tickets/:key/steps/order` | `ReorderSteps` | 204 (sets `position` 0..n-1; 400 unless the ids are exactly the task's steps) |
| PUT | `/api/tickets/:key/children/order` | `ReorderChildren` | 204 (sets the children's `position` 0..n-1; 400 unless the keys list every direct child of the submitted kinds exactly once. Omitted kinds keep their slots) |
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
| POST | `/api/realms` | `CreateRealm` | `Realm` (see Realms) |
| PATCH | `/api/realms/:prefix` | `UpdateRealm` | `Realm` |
| DELETE | `/api/realms/:prefix` | | 204, or 409 while it has tickets or is the only realm |
| POST | `/api/backlog/lists` | `CreateBacklogList` | `BacklogList` (`position = max + 1`) |
| PATCH | `/api/backlog/lists/:id` | `UpdateBacklogList` | `BacklogList` |
| DELETE | `/api/backlog/lists/:id` | | 204 (see below) |
| POST | `/api/backlog/move` | `BacklogMove` | 204 |
| GET | `/api/links/targets?q=<text>&limit=20&realm=<prefix>` | | `Parents` (all params optional) |
| POST | `/api/links` | `CreateLink` | `Link` as `from` reads it (see Links) |
| DELETE | `/api/links/:id` | | 204 |

A goal or task without a parent needs `realm` on create (`400 realm is required for a ticket without a parent`). A child, and every routine, takes its parent's realm; sending a different `realm` with a parent is `400`. A new backlog list needs `realm`, and only tasks of that realm can join it (`409`).

Create defaults: goal `backlog`, task `backlog` with no parent (`todo` if created pinned), step `todo`, routine `building` with `weekdays` all 7, `every_n_weeks` 1, `anchor_date` today. The server generates every id as a UUIDv7.

**Task environment appearance.** REST returns `icon` and `color` for each environment, including environments in the sidebar. The optional `icon` field stores a Phosphor icon name and must match `^[A-Z][A-Za-z0-9]{1,40}$` or be `null`. The client checks whether the icon exists. The optional `color` field accepts `orange`, `blue`, `teal`, `violet`, `slate`, `amber`, `rose`, `green` or `null`. Both default to `null` on create. On PATCH, omit a field to retain it or send `null` to restore its default. The web app uses a MapPin icon and a muted tone for the respective defaults.

**Ticket deletes.** A ticket with children can be deleted only after they have been moved or deleted, whatever its kind. REST returns `409` with an error such as `{"error":"LIFE-3 has 3 tasks, 1 routine; move or delete them first"}`. Deleting a ticket also deletes what it owns: its comments, labels, spaces and links, a task's steps and their environment assignments, and a routine's schedule and ticks. Deleting a step also deletes its environment assignments. A child whose parent is removed some other way keeps its row with `parent_id = NULL` (the foreign key is `ON DELETE SET NULL`).

**Step moves.** PATCH a step with a different `task_key` to append it to the destination task.

**Ticks.** `PUT` accepts `success`, `fail` and `skip` for any past date or today. `success` and `fail` upsert a record with `ticked_at = now`. `skip` and `DELETE` both remove the record. Both return the resulting `DayTick`. Future dates and tickets that aren't routines return `400`. The calendar cycles success → fail → skip.

**Backlog move.** PATCH a task with `backlog_list_id` to append it to a different list. Use `null` for general. To choose a position, use `POST /api/backlog/move`. In one transaction: set the item's `backlog_list_id = list_id`, take the target list's visible items (see the membership rule; with `realm`, only that realm's, as the filtered page shows them) in display order without the moved item, insert the item at `index` (clamped), and rewrite `backlog_position = 0..n-1` for all of them. Undo is another move back to the old list and index, which the client remembers.

**Delete list.** In one transaction: set `backlog_list_id = NULL, backlog_position = NULL` on its tasks (they move to the end of the general list), then delete the list.

**Frontend notes.** After any write, invalidate the TanStack Query cache broadly (`sidebar`, the current page, the detail). There's no need to patch caches by hand. The last task used by the New step dialog lives in `localStorage`.

## Derived logic

Data is small. The simplest correct implementation loads the relevant rows, such as all tickets for breadcrumbs, and computes in Rust. There's no need for clever SQL.

### Basics

- **Open**: goal or task status not in (`done`, `cancelled`). An open step has status `todo` or `wip`.
- **Breadcrumb** of a ticket: walk the parents up to the root and list them root first, excluding the ticket. A ticket with no parent has `[]`.
- **Root goal** of a task or routine is `breadcrumb[0]` when it is a goal crumb. A parentless task has none.
- **Descendants** of a goal or task: every ticket reachable through `parent_id`, including nested tasks at any depth.

- **Step environments**: `environment_ids` is a distinct list of environment ids, in the environments' own order. On create, omission defaults to `[]`. On PATCH, omit the field to keep the current set or send an array to replace it. Send `[]` to clear the set. Task summaries carry the union of the environments of the task's open steps.

### Realms

- A realm is a separate area such as Life or HomeLab, with its own key prefix, name, colour and place in the list (`realms`). Every goal, task, routine and backlog list belongs to exactly one realm; steps, comments and links belong to their ticket. Labels, spaces and environments are shared by every realm.
- **Prefix rules.** 1 to 10 letters A–Z, unique, sent in any case and stored upper-case. `G`, `T`, `R` and `P` are reserved, since they were the type prefixes of old keys (`400`). A prefix that was ever renamed away or deleted is retired for good (`retired_prefixes`): it can never be used again and its keys never resolve (`409`).
- **Colour** is one of `lavender`, `blue`, `green`, `amber`, `red`, `teal`, `pink`, `slate`. Omitted on create, the server picks the least-used colour in that order.
- **Create** appends the realm (`position = max + 1`) with a sequence starting at 1. **Update** renames it, changes the colour, moves it to index `position` (the others close up), or changes the prefix. A new prefix gives every ticket in the realm a new key with the same number and retires the old prefix. **Delete** is refused (`409`) while the realm has tickets, or when it is the only realm; its prefix is retired.
- **Trees never cross realms.** A child always takes its parent's realm. Attaching a ticket under a parent in another realm is `409` (`HMLB-1 is in HomeLab, but LIFE-4 is in Life: a parent and its child must be in the same realm`), and so is a backlog list of another realm.
- **Moving a tree.** PATCH a top-level goal or task with another `realm` to move it with its whole subtree, in one transaction. Each ticket takes the next number of the destination realm, root first and then by depth and manual order, so it gets a new key; the old key stops resolving. Each moved ticket gets an ordinary comment `Migrated: LIFE-123 -> HMLB-5`. Every moved task goes to the end of the general Backlog, after the rows already there, in that same order; a named list belongs to the old realm, so its tasks leave it. Changing the realm of a child is `400` (`LIFE-5 belongs to its parent's realm; move the top-level ticket to move the whole tree`), and so is changing `realm` and `parent` in one request.
- **Order across realms.** Lists that order tickets by key number compare numbers within a realm; in All realms, where numbers repeat, they fall back to creation order.
- **Keys are re-checked in the write.** A write addressed by key resolves the key again inside its transaction, so a realm move or prefix change that commits first makes the old key a `404` instead of letting the write land on the moved ticket.
- Migration `0013` created the realm Life (`LIFE`) and moved every ticket and list into it with its number unchanged, so `T-31` became `LIFE-31`.

### Ticket keys

- Every ticket has a human-readable `key`: its realm's prefix, `-`, and a number, such as `LIFE-31` or `HMLB-5`. The API names tickets only by key: routes, request bodies, responses and MCP tool arguments. The primary key is a UUIDv7 that the API doesn't expose for tickets.
- Each realm has its own number sequence (`key_sequences`), shared by all kinds, so a number is unique within its realm. A new ticket takes its realm's next number. A number is never reused, even after its ticket is deleted or moved away. Older migrations gave routines numbers after the existing tickets (`0011`) and turned every project into a task with a new number (`0012`); those old numbers stay retired.
- **Lookup** goes by prefix and number: a key is a realm prefix in any case, `-`, then a positive number, so `life-3` finds `LIFE-3`. Old type-prefixed keys such as `T-31`, `G-1`, `R-3` or `P-2` are rejected with `400` and no alias, and so is a prefix no realm has now, retired ones included. Where a kind matters, such as a parent or a tick, the found ticket's kind is checked.

### Labels

- Tickets carry `labels: string[]`, ordered by name case-insensitively. Steps have none.
- Create and PATCH take `labels: string[]`, which replaces the whole set. Omit it to keep the set and send `[]` to clear it.
- Normalization (shared by REST and MCP): trim each label and join inner whitespace runs with `-` (`"deep work"` → `"deep-work"`). Empty labels return `labels must not be empty`, and labels longer than 50 characters return `labels must be at most 50 characters`. Duplicates are dropped case-insensitively, keeping the first.
- Labels match case-insensitively everywhere. An existing label keeps the casing it was first created with, so sending `"HEALTH"` links to an existing `"health"`.
- There is no label management. A label is created on first use and deleted by the write that removes its last link. Deleting a ticket removes its links.

### Spaces

- A space is a scope such as `homelab`, `household` or `android-launcher`, for narrowing searches and pages. Tickets carry their own `spaces: string[]`, stored in `spaces` and `ticket_spaces`, with exactly the label rules above: same normalization (errors say `spaces …`), case-insensitive matching with the first casing kept, replace-the-whole-set writes, created on first use and deleted with their last link.
- **Inheritance is a union.** An item's `effective_spaces` are its own spaces plus those of every ancestor (task → parent tasks → goal), sorted case-insensitively. A task tagged `android` under a `homelab` goal is in `{android, homelab}`. A child can add spaces but cannot remove inherited ones. Steps and comments have no spaces of their own and use their ticket's effective set.
- Every detail returns `spaces`, `effective_spaces` and `inherited_spaces` (each inherited name with the nearest ancestor crumb that sets it). Board cards, Backlog rows, All items rows, Goals rows, routine rows and tree children return `spaces` and `effective_spaces`.
- Filters take one space name, match it case-insensitively against the effective set, and are optional everywhere: `/api/board` and `/api/backlog` take `space`, and so do the MCP tools `search`, `get_outline`, `search_tasks` and `get_backlog`.

### Parent search

- `q` defaults to an empty string. Match a case-insensitive substring in the ticket's name or path. A `q` that is a key (see Ticket keys) also matches the goal or task with that number, ranked first.
- `kinds` defaults to `goal,task`. Pass a comma-separated subset of `goal` and `task`. `exclude` takes a key and removes that ticket and all its descendants.
- `path` joins ancestor names root first with ` › `, excluding the ticket itself. Goals without a parent have an empty path.
- Name prefix matches come first, then goals before tasks, then case-insensitive name, with key number breaking ties. For an empty query, all names qualify as prefix matches. Return the first `limit` tickets (default 20).
- `realm` (a prefix) ranks that realm's tickets before the others, right after an exact key match; other realms' tickets are still listed, each with its `realm`, so the web app can show them as unavailable parents. `/api/links/targets` ranks the same way, since links may cross realms.

### Links

- The link picker searches `/api/links/targets` for goals, tasks and routines by name, path or ticket key. It uses the parent search ranking, with routines after tasks, and defaults to 20 results. Unlike task search, link targets include tickets in every status, including done and cancelled.

- A link joins any two tickets. `type` is read from the `from` side: `blocks` (inverse `blocked_by`), `depends_on` (inverse `required_by`) or the symmetric `relates_to`. The registry is `links::TYPES` on the server and `linkTypes` in the web.
- `CreateLink` is `{type, from, to}` with two keys, and accepts all five names. An inverse name is stored as its counterpart with `from` and `to` swapped, and `relates_to` stores the smaller ticket id first. Creating a link that exists returns the existing one, so A–B and B–A can't both exist.
- Errors: an unknown type or a link from a ticket to itself is `400` (`A ticket cannot link to itself`). An unknown key is `404`.
- Every detail includes `links: Link[]`, ordered by type (`blocks`, `blocked_by`, `depends_on`, `required_by`, `relates_to`) and then creation. `type` and `label` read from the side whose detail lists the link, such as `blocked_by` and `is blocked by`.
- Deleting a ticket deletes its links in both directions through the foreign keys.

### Progress

- **Task progress** counts units. Each of the task's own steps is one unit, done when its status is `done` or `skip`. Each child task adds its units: a `done` child counts all of its units as done, a `cancelled` child adds nothing, and a child with no steps and no child tasks counts as one unit, done only when the child is `done`. A task with no steps and no children has `{0, 0}`.
- **Goal progress** adds up the progress of its direct child tasks by the same rule, plus the progress of its child goals. Routines don't count. With nothing to count it is `{0, 0}`.
- **Goal contents**: counts of descendant routines and tasks at any depth, with every status.
- **Goal last activity**: the max of `updated_at` over the goal, its descendant tickets and their steps, and `ticked_at` of its descendant routines' ticks.
- **pinned_step_count**: pinned open steps of the task and of all its descendant tasks.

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

- With `realm`, everything below counts only that realm's tickets.
- `counts.focus` = open Due steps + open Pinned steps (no env filter) + routines today whose today value is `pending`.
- `counts.board` = pinned open tasks. `counts.goals` = open goals. `counts.routines` = routines with status `building`. `counts.backlog` = all backlog items (general plus lists).
- **pinned**: the pinned goals, by key number, with their progress. A pinned task belongs on the Board and isn't listed here.
- **environments[].count**: the number of steps in Due ∪ Pinned (open, no env filter) with that environment. A step contributes once to each of its environments.

### Board

- `pinned=true` (the default) includes only pinned tasks. `pinned=false` includes all tasks subject to the column and goal rules.
- `goals` is a comma-separated list of goal keys, such as `LIFE-1,HMLB-4`; it matches whole keys, so `LIFE-1` and `HMLB-1` are different goals. Each key must name a goal: a malformed key, an old type-prefixed key such as `G-1`, a retired or unknown prefix, a missing number or another kind of ticket is `400`. With a nonempty list, include tasks whose goal is in the list, including tasks nested under any number of tasks. Omit `goals` or pass an empty value to include all goals and tasks without a goal.
- Columns: `todo` ← backlog + todo (a pinned task is normally past backlog), `in_progress` ← in_progress, `paused_blocked` ← paused + blocked, and `done_cancelled` ← done + cancelled with `local_date(updated_at) >= today − 6` (the last 7 days, today included).
- Every matching task is its own `task` item with its breadcrumb, whether or not its parent is a task.
- Ordering: tasks by `pinned_at` ascending (null first), then by key number.
- `task_count` is the number of items in the column.
- Dropping a card on a column is a client-side `PATCH /api/tickets/:key {status}` using the column's first status (`todo`, `in_progress`, `paused`, `done`).

### Backlog membership

- Members are tasks whose own status is `backlog` (any parent, or none), except a task whose parent is also a task in `backlog`. That task isn't listed, but it keeps its list and position and reappears there once its parent leaves the backlog. An item that leaves `backlog` keeps its `backlog_list_id` and `backlog_position`, so it returns to the same place if set back.
- An item with `backlog_list_id = NULL` is in `general`. Otherwise it is in that list.
- Order within a list: `backlog_position` ascending, with `NULL` last, then `created_at` ascending.
- Lists are ordered by their realm's `position`, then their own `position`, then id. A newly created task lands at the end of the general list (or of `backlog_list_id` for a task created from a list). `BacklogMove.index` counts the rows the list shows, so hidden child tasks keep their place.

### Goals and routines pages

- `GoalsPage.groups` has only non-empty groups, in the order `in_progress, formalized, backlog, paused, blocked, done, cancelled`, with goals by key number inside each group. `GoalsPage.no_goal` lists the top-level tasks that have child tasks, by key number, with their progress.
- `RoutinesPage.groups` has only non-empty groups, in the order `building, backlog, paused, accomplished, failed`, with routines by key number inside each group.
- `TreeNode` children, as on the goal and task detail pages, are in their manual order. A goal's or task's direct children share one `position` space per parent (ties: goals, tasks, routines, then internal ID); each level is ordered independently. A new child, and a ticket moved to a new parent, goes to the end (`max + 1`). Tasks without a parent ignore `position`. `position` is not part of any response. A task node includes its full subtree of child tasks and routines; its steps stay on the task's own page. A child goal includes its progress and links to its own detail by key.

## MCP tools

The MCP endpoint is `/mcp` over stateless streamable HTTP, supporting only protocol version `2026-07-28`. Requests require the `MCP-Protocol-Version` and `Mcp-Method` headers and protocol version, client capabilities and client info in `_meta`; `tools/call` also requires the tool name in `Mcp-Name`. There is no initialize handshake or session. Responses use JSON. GET and DELETE are not supported. Tools share validation and mutations with REST. Results are JSON in text content, except `get_outline` and `get_hierarchy`, which return plain text. Tool errors set `isError: true` and carry the error message in text content.

Tools declare read-only, additive, in-place modification, or destructive annotations; all are limited to the local database.

| Tool | Arguments | Returns |
|---|---|---|
| `get_version` | | `{version: string}` |
| `list_realms` | | `Realm[]` by position |
| `create_realm` | `prefix: string, name: string, color?: RealmColor` | `Realm` |
| `update_realm` | `prefix: string, name?: string, color?: RealmColor, new_prefix?: string, position?: number` | `Realm`. `new_prefix` rekeys every ticket in the realm and retires the old prefix. |
| `delete_realm` | `prefix: string` | `{prefix, deleted: true}`; an error while the realm has tickets or is the only one |
| `get_focus` | `env_id?: Uuid, show_done?: boolean, compact?: boolean, realm?: string` | Compact Focus by default. Pass `compact: false` for full `Focus`. |
| `get_backlog` | `space?: string, realm?: string` | `Backlog` (tasks in `backlog` status), only rows in `space` when given |
| `list_goals` | `realm?: string` | `GoalsPage` |
| `list_routines` | `realm?: string` | `RoutinesPage` |
| `list_environments` | | `{id: Uuid, name: string}[]` |
| `list_spaces` | `realm?: string` | `{name, count, inherited_count}[]`, most used first: `count` is tickets that set the space themselves, `inherited_count` tickets that only inherit it |
| `get_item` | `key: ItemKey` | The matching detail type |
| `search_tasks` | `q: string, space?: string, realm?: string` | Up to 20 open tasks (in `space` when given), most recently updated first. An empty query matches all open tasks. |
| `search` | `query: string, kinds?: SearchKind[], limit?: number (1–50, default 10), min_score?: number (default 0.35), include_done?: boolean, space?: string, realm?: string` | `SearchHit[]`, best first. See "Semantic search" below. |
| `get_outline` | `include_done?: boolean, steps?: boolean, root?: ItemKey, space?: string, realm?: string` | Text outline of every realm, of one `realm`, or of `root`'s subtree. |
| `get_hierarchy` | `key: ItemKey`, or `id: Uuid` of a step or comment | Text: the ancestor chain from the root down to the row. |
| `create_goal` | `CreateGoal` | `Goal`; `realm` is required without a `parent` |
| `create_task` | `CreateTask` | `Task`; `realm` is required without a `parent` |
| `create_child` | `parent_key: ItemKey` + `CreateTask` without `parent` or `realm` | `Task`, created under `parent_key`, in its realm |
| `create_routine` | `CreateRoutine` | `Routine` |
| `add_step` | `task_key: ItemKey` + `CreateStep` | `Step` |
| `add_steps` | `task_key: ItemKey, steps: CreateStep[]` | `Step[]` in input order. The batch is atomic. |
| `update_goal` | `key: ItemKey` + `UpdateGoal` | `Goal`; `realm` moves a top-level goal and its tree (see Realms) |
| `update_task` | `key: ItemKey` + `UpdateTask` | `Task`; `realm` moves a top-level task and its tree |
| `update_routine` | `key: ItemKey` + `UpdateRoutine` | `Routine` |
| `update_step` | `id: Uuid` + `UpdateStep` | `Step` |
| `attach_child` | `key: ItemKey, parent_key: ItemKey` | The updated entity, moved under `parent_key` with the parent rules, the cycle check and the same-realm rule |
| `detach_parent` | `key: ItemKey` | The updated entity with no parent. Routines need a parent, so a routine is a tool error. |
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

On update, send fields directly alongside `key` or `id`. Each create and update tool advertises its own status enum in `tools/list`. Omit a field to retain its value. Use `null` to clear nullable fields. `parent` is a goal's or task's key, or `null` for a parentless ticket. `realm` is a realm prefix in any case; the list and search tools take it as a filter and cover every realm without it. Use YYYY-MM-DD for dates. Sending `environment_ids`, `labels` or `spaces` replaces the whole set. Send `[]` to clear it. Every create and update tool accepts `labels` and `spaces` with the REST normalization, and `deadline`, since tickets share those columns.

**Keys in tool arguments.** Every argument that names a ticket takes its key (see Ticket keys). The found ticket's kind must fit, or the tool errors, e.g. `LIFE-1 is a goal, but update_task needs a task` or `LIFE-2 is a routine, but parent needs a goal or task`. An unknown key errors with `LIFE-99 not found`, and an old type-prefixed key such as `T-31` with an invalid-key error. The CLI mirrors the arguments as `--key`, `--task-key`, `--parent-key`, `--keys`, `--from` and `--to`.

MCP and CLI environment objects contain only `id` and `name`.

Compact Focus has exactly `due`, `routines` and `pinned`. Due and pinned groups have `task: {kind, key, name, status, deadline}` and `steps: [{id, text, status, due}]`. Routine groups have `parent: {kind, key, name, status} | null` and `routines: [{kind, key, name, status, today}]`, where `today` is an `EffectiveTick` value.

**Routine days are runs in MCP.** Wherever REST returns `TickRecord[]` (`RoutineDetail.days`, `RoutineRow.week`, the full Focus `rail.routines[].week`), MCP returns runs of consecutive dates with the same value instead: `Array<{ from: DateStr; to: DateStr; value: 'success' | 'fail' }>`, oldest first, with `from == to` for a single day. Gaps between runs are skipped days. Runs never include future dates. There is no `ticked_at` and no separate today field: today is in a run if it has a record; otherwise it is pending when `scheduled_today` is true, else skipped.

Tick dates default to today. Use `success` or `fail` to store a result and `skip` to delete it. `value` is the effective value for the requested date after the write, in the same transaction as the returned streak.

`delete_item` follows the ticket deletion rules above. For a ticket with children, it returns a tool error with the same message as REST.

### Outline and hierarchy text

`get_outline` and `get_hierarchy` need no model; they read the main database. Lines are indented two spaces per level. A ticket line reads `<key> <name> [status]`, such as `LIFE-19 Register for telc [todo]`. Routines add their schedule: `LIFE-4 Lessons with the tutor (Tue, Thu) [building]`. Steps read `S <id> <text> [status]`.

Without `root` or `realm`, `get_outline` prints one block per realm, in realm order, each opening with a line `Realm <prefix> <name>` (empty realms included) and indented like the rest. With `realm` it prints only that realm's block without the header line. In each block it lists goals by key number, each followed by its children in their manual order (the order of `get_item` children), then a `No goal` line with the parentless tasks (each with its subtree) and then the parentless routines, by position, indented under it. The line is left out when nothing is under it. `steps: true` adds each task's steps in their order. Unless `include_done` is true, closed tickets are hidden together with their subtrees. Closed means done, cancelled or accomplished, and for steps done or skip. `root` always shows the root line itself. A missing root is a tool error such as `LIFE-9 not found`.

`space` keeps only subtrees in that effective space. A ticket that sets the space keeps its whole subtree, since everything under it inherits the space. An ancestor outside the space stays as a context line ending in ` (outside space)` when something below it sets the space, and everything else is left out; so is the `No goal` line when nothing under it matches. With `root`, a root that already inherits the space shows its whole subtree. For example, `space: "android"`:

```
HMLB-3 Homelab [in_progress] (outside space)
  HMLB-9 Android launcher [todo]
    HMLB-21 Icon pack [todo]
```

`get_hierarchy` returns the chain from the root (a parentless ticket) down to the row, at increasing depth, so nested tasks show at every level. A step's chain ends with its task, then the step line. For a comment the chain is its ticket's, followed by `C <id> comment: <first 80 characters of the body>`. An unknown key or id is a tool error such as `LIFE-999 not found`.

### Semantic search

`SearchKind` is `goal`, `task`, `routine`, `step` or `comment`.

```ts
type PathItem = { kind: TicketKind; key: ItemKey; name: string };
type SearchHit = {
  kind: SearchKind;
  key?: ItemKey;     // tickets
  id?: Uuid;         // steps and comments
  exact?: true;      // the query named this item's key
  name?: string;     // goals, tasks, routines
  text?: string;     // steps and comments; at most 160 characters, whitespace collapsed
  status?: string;   // everything except comments
  parent?: PathItem; // comments only: the ticket the comment belongs to
  path: PathItem[];  // ancestors from the root (a parentless ticket) down to the direct parent (for comments, the parent's ancestors)
  spaces: string[];  // effective spaces: the hit's own plus every ancestor's
  score: number;     // cosine similarity, 3 decimals; 1 for exact key hits
};
```

**Keys in the query.** Every key in the query (such as `LIFE-3` in `"what's left on LIFE-3?"`, any case, see Ticket keys) that names an existing ticket comes first, in query order, as a hit with `exact: true` and score 1. Exact hits ignore `kinds`, `realm`, `space`, `include_done` and `min_score`, since the query names the item; semantic hits follow without repeating them. Keys resolve from the main database, so while semantic search is disabled or warming up a query with a known key returns only its exact hits instead of the error below.

Ranking is pure semantic cosine similarity. There is no keyword fusion. The model is EmbeddingGemma 300M (fastembed `EmbeddingGemma300MQ4`, 4-bit ONNX, 768 dimensions, CPU). It is multilingual, so a German query finds English items. Documents use the prompt `title: none | text: …` and queries use `task: search result | query: …`. Inputs are truncated to 2048 tokens. Each goal, task, routine, step and comment is one document. Its text names the kind and includes the ancestor names, the labels, the effective spaces and the description, e.g. `Task: Register for the telc B1 exam. In: Get citizenship › Pass telc B1 test. Labels: paperwork. Spaces: paperwork. …`. A step's path ends with its task, and a comment's path ends with its ticket.

Search keeps hits whose unrounded cosine score is at least **0.35** by default. This cutoff was calibrated on English, German and paraphrased queries against the demo data. `min_score` overrides the cutoff and is clamped to 0–1. Use `min_score: 0` (CLI `--min-score 0`) to get raw ranked matches. `limit` caps the number of hits after filtering. An empty array is valid. Use `get_outline` to browse.

Unless `include_done` is true, hits that are closed, or that sit under a closed ancestor, are dropped. Closed has the same meaning as in the outline. `kinds` restricts the kinds returned, and `space` keeps hits whose effective spaces include it (case-insensitive). Both filter after scoring over every stored vector, so `limit` still fills. Hits for items deleted since the last index sync are dropped too.

Search is disabled unless the server runs with `GOALIATH_ACCEPT_GEMMA_TERMS=true`. Without it, `search` returns the tool error `Semantic search is disabled: set GOALIATH_ACCEPT_GEMMA_TERMS=true to accept the Gemma terms (https://ai.google.dev/gemma/terms) and enable it.` When enabled, a background task downloads the model on first start, then loads it and indexes. Until the first full sync finishes, `search` returns an error instead of partial results: `Semantic search is warming up: the model is downloading or loading. Try again shortly.` or `Semantic search index is warming up (N/M documents). Try again shortly.` If loading fails, the error is `Semantic search is unavailable: <reason>`.

Vectors live in a separate cache file, `embeddings.db`, with a `docs(kind, id, hash, vector)` table. Ranking is a brute-force `vec_distance_cosine` scan using sqlite-vec. The main database has no search tables. Deleting the cache file is always safe, because the next start rebuilds it, and a schema or model version change rebuilds it too. After any commit to the main database (detected through `PRAGMA data_version`, polled every 1.5 s), a background sync re-embeds only the documents whose text hash changed, which includes descendants whose ancestor was renamed. It also deletes vectors for removed items. Writes never wait for embedding.
