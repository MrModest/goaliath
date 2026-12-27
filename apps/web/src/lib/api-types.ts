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
