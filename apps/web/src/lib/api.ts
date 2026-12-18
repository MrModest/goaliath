import {
  keepPreviousData,
  type QueryClient,
  useMutation,
  useMutationState,
  useQuery,
  useQueryClient,
} from "@tanstack/react-query"
import type * as Api from "./api-types"

export async function apiRequest<T>(
  path: string,
  options?: { method?: string; body?: unknown; signal?: AbortSignal }
): Promise<T> {
  const { method, body, signal } = options ?? {}
  const response = await fetch(`/api${path}`, {
    method,
    signal,
    ...(body === undefined
      ? {}
      : {
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify(body),
        }),
  })
  if (response.status === 204) return undefined as T
  const data = await response.json().catch(() => undefined)
  if (typeof data?.error === "string") throw new Error(data.error)
  if (!response.ok) throw new Error(`Request failed (${response.status})`)
  if (data === undefined) throw new Error("Expected a JSON response")
  return data as T
}

function withSearch(
  path: string,
  params: Record<string, string | number | boolean | undefined>
) {
  const search = new URLSearchParams()
  for (const [key, value] of Object.entries(params)) {
    if (value !== undefined) search.set(key, String(value))
  }
  return search.size ? `${path}?${search}` : path
}

function useRead<T, Wire = T>(
  path: string,
  enabled = true,
  select?: (data: T) => T,
  normalize?: (data: Wire) => T
) {
  return useQuery({
    queryKey: ["api", path],
    queryFn: async ({ signal }): Promise<T> => {
      const data = await apiRequest<Wire>(path, { signal })
      return normalize ? normalize(data) : (data as unknown as T)
    },
    enabled,
    select,
  })
}

// ---------- optimistic cache patching ----------

type EntityKind = "goal" | "project" | "task" | "step" | "routine"
type Json = Record<string, unknown>

// Which entity an object under this key is. Objects with their own `kind` field override it.
const keyKinds: Record<string, EntityKind> = {
  goal: "goal",
  goals: "goal",
  project: "project",
  projects: "project",
  task: "task",
  tasks: "task",
  routines: "routine",
  steps: "step",
  coming_up: "step",
}
const rootKinds: Record<string, EntityKind> = {
  goals: "goal",
  projects: "project",
  tasks: "task",
  routines: "routine",
}

function isComplete(status: unknown) {
  return status === "done" || status === "skip"
}

/** Rewrite every cached copy of one entity (detail pages, lists, trees, Focus, Board, sidebar). */
function patchEntity(
  value: unknown,
  kind: EntityKind | undefined,
  target: { kind: EntityKind; id: Api.Id },
  update: (entity: Json) => Json
): unknown {
  if (Array.isArray(value)) {
    let changed = false
    const next = value.map((item) => {
      const patched = patchEntity(item, kind, target, update)
      changed ||= patched !== item
      return patched
    })
    return changed ? next : value
  }
  if (!value || typeof value !== "object") return value
  let object = value as Json
  const own =
    typeof object.kind === "string" && object.kind in keyKinds
      ? (object.kind as EntityKind)
      : kind
  for (const [key, child] of Object.entries(object)) {
    if (!child || typeof child !== "object") continue
    const patched = patchEntity(child, keyKinds[key], target, update)
    if (patched === child) continue
    object = { ...object, [key]: patched }
    // Keep "2/3 steps" counters in step with optimistic step statuses.
    if (key === "steps" && Array.isArray(child)) {
      const delta =
        (patched as Json[]).filter((step) => isComplete(step.status)).length -
        (child as Json[]).filter((step) => isComplete(step.status)).length
      const owner = object.progress ? object : (object.task as Json | undefined)
      const progress = owner?.progress as Api.Progress | undefined
      if (delta && owner && progress) {
        const fixed = { ...owner, progress: { ...progress, done: progress.done + delta } }
        object = owner === object ? fixed : { ...object, task: fixed }
      }
    }
  }
  return own === target.kind && object.id === target.id ? update(object) : object
}

function mergeFields(patch: Json): (entity: Json) => Json {
  return (entity) => {
    const next = { ...entity }
    for (const [key, value] of Object.entries(patch))
      if (key in entity) next[key] = value
    if (typeof patch.pinned === "boolean" && patch.pinned !== entity.pinned) {
      if ("pinned_at" in entity)
        next.pinned_at = patch.pinned ? new Date().toISOString() : null
      if ("pin_age_days" in entity) next.pin_age_days = patch.pinned ? 0 : null
    }
    return next
  }
}

const boardColumn: Record<Api.TaskStatus, Api.BoardColumnId> = {
  backlog: "todo",
  todo: "todo",
  in_progress: "in_progress",
  paused: "paused_blocked",
  blocked: "paused_blocked",
  done: "done_cancelled",
  cancelled: "done_cancelled",
}

/** Move a task card to the column of its new status, keeping its project wrapper. */
function moveOnBoard(board: Api.Board, taskId: Api.Id, status: Api.TaskStatus): Api.Board {
  let card: Api.TaskSummary | undefined
  let wrapper: Extract<Api.BoardItem, { kind: "project" }> | undefined
  let crumbs: Api.Breadcrumb = []
  const target = boardColumn[status]
  const columns = board.columns.map((column) => {
    const items = column.items.flatMap((item): Api.BoardItem[] => {
      if (item.kind === "task") {
        if (item.task.id !== taskId) return [item]
        card = item.task
        crumbs = item.breadcrumb
        return []
      }
      const task = item.tasks.find(({ id }) => id === taskId)
      if (!task) return [item]
      card = task
      wrapper = item
      const tasks = item.tasks.filter(({ id }) => id !== taskId)
      return tasks.length ? [{ ...item, tasks }] : []
    })
    return items.length === column.items.length
      ? column
      : { ...column, items, task_count: column.task_count - 1 }
  })
  if (!card) return board
  const moved = { ...card, status }
  return {
    ...board,
    columns: columns.map((column) => {
      if (column.id !== target) return column
      const host = wrapper
      const existing =
        host &&
        column.items.find(
          (item) => item.kind === "project" && item.project.id === host.project.id
        )
      const items: Api.BoardItem[] = !host
        ? [...column.items, { kind: "task", task: moved, breadcrumb: crumbs }]
        : existing
          ? column.items.map((item) =>
              item === existing && item.kind === "project"
                ? { ...item, tasks: [...item.tasks, moved] }
                : item
            )
          : [...column.items, { ...host, tasks: [moved] }]
      return { ...column, items, task_count: column.task_count + 1 }
    }),
  }
}

/** The Backlog lists only items in backlog status, so a status change takes a row off it. */
function keepBacklog(backlog: Api.Backlog): Api.Backlog {
  const keep = (items: Api.BacklogItem[]) => items.filter((item) => item.status === "backlog")
  return {
    general: keep(backlog.general),
    lists: backlog.lists.map((list) => ({ ...list, items: keep(list.items) })),
  }
}

type Snapshot = Array<[readonly unknown[], unknown]>

function patchCache(
  client: QueryClient,
  target: { kind: EntityKind; id: Api.Id },
  update: (entity: Json) => Json,
  extra?: (path: string, data: unknown) => unknown
) {
  for (const [key, data] of client.getQueriesData({ queryKey: ["api"] })) {
    if (data === undefined) continue
    const path = String(key[1])
    const root = rootKinds[path.split("/")[1]]
    const isDetail = /^\/[a-z]+\/\d+$/.test(path)
    let next = patchEntity(data, isDetail ? root : undefined, target, update)
    if (extra) next = extra(path, next)
    if (path === "/backlog" && next !== data) next = keepBacklog(next as Api.Backlog)
    if (next !== data) client.setQueryData(key, next)
  }
}

function useWrite<TBody, TResult>(
  method: string,
  path: string | ((body: TBody) => string),
  options?: {
    mutationKey?: string[]
    scope?: { id: string }
    body?: (input: TBody) => unknown
    /** Patch the cache before the request; rolled back on error. */
    optimistic?: (client: QueryClient, input: TBody) => void
    /** Write the server's answer into the cache before the background refetch. */
    applyResult?: (client: QueryClient, result: TResult, input: TBody) => void
    /** Paths not to refetch afterwards, e.g. a deleted item's own reads (they'd 404 before navigating away). */
    skipRefetch?: (path: string) => boolean
  }
) {
  const client = useQueryClient()
  return useMutation({
    mutationKey: options?.mutationKey,
    scope: options?.scope,
    mutationFn: (input: TBody) =>
      apiRequest<TResult>(typeof path === "string" ? path : path(input), {
        method,
        body: options?.body ? options.body(input) : input,
      }),
    onMutate: async (input): Promise<Snapshot | undefined> => {
      if (!options?.optimistic) return
      // Patch first, then stop in-flight reads from overwriting the optimistic state.
      const snapshot = client.getQueriesData({ queryKey: ["api"] })
      options.optimistic(client, input)
      await client.cancelQueries({ queryKey: ["api"] }, { revert: false })
      return snapshot
    },
    onError: (_error, _input, snapshot) => {
      for (const [key, data] of snapshot ?? []) client.setQueryData(key, data)
    },
    onSuccess: (result, input) => options?.applyResult?.(client, result, input),
    onSettled: () => {
      // Never block on the refetch; skip it while other writes are in flight so stale reads can't flicker back.
      // ponytail: refetches every active ["api"] query (current page + sidebar); scope per kind if that gets slow.
      if (client.isMutating() <= 1)
        void client.invalidateQueries({
          queryKey: ["api"],
          predicate: (query) => !options?.skipRefetch?.(String(query.queryKey[1])),
        })
    },
  })
}

function optimisticUpdate<T extends object>(kind: EntityKind, id: Api.Id) {
  return (client: QueryClient, patch: T) =>
    patchCache(client, { kind, id }, mergeFields(patch as Json))
}

export function useSidebar() {
  return useRead<Api.Sidebar>("/sidebar")
}
export function useBoard(
  filters: { pinned?: boolean; goals?: string | number; space?: string } = {}
) {
  return useRead<Api.Board>(withSearch("/board", filters))
}
export function useBacklog() {
  return useRead<Api.Backlog>("/backlog")
}
export function useAllItems() {
  return useRead<Api.BacklogItem[]>("/items")
}
export function useGoals(enabled = true) {
  return useRead<Api.GoalsPage>("/goals", enabled)
}
export function useGoal(id: Api.Id) {
  return useRead<Api.GoalDetail>(`/goals/${id}`)
}
export function useProjects() {
  return useRead<Api.ProjectOption[]>("/projects")
}
export function useProject(id: Api.Id) {
  return useRead<Api.ProjectDetail>(`/projects/${id}`)
}
export function useTaskSearch(q = "", enabled = true) {
  return useRead<Api.TaskOption[]>(withSearch("/tasks/search", { q }), enabled)
}
export function useEnvironments() {
  return useRead<Api.Environment[]>("/environments")
}
export function useComments(kind: Api.CommentableKind, id: Api.Id) {
  return useRead<Api.Comment[]>(`/${kind}/${id}/comments`)
}

export function useCreateGoal() {
  return useWrite<Api.CreateGoal, Api.Goal>("POST", "/goals")
}
export function useUpdateGoal(id: Api.Id) {
  return useWrite<Api.UpdateGoal, Api.Goal>("PATCH", `/goals/${id}`, {
    optimistic: optimisticUpdate("goal", id),
  })
}
export function useDeleteGoal(id: Api.Id) {
  return useDeleteDetail("goals", id)
}
export function useCreateProject() {
  return useWrite<Api.CreateProject, Api.Project>("POST", "/projects")
}
export function useUpdateProject(id: Api.Id) {
  return useWrite<Api.UpdateProject, Api.Project>("PATCH", `/projects/${id}`, {
    optimistic: optimisticUpdate("project", id),
  })
}
export function useDeleteProject(id: Api.Id) {
  return useDeleteDetail("projects", id)
}
export function useCreateTask() {
  return useWrite<Api.CreateTask, Api.Task>("POST", "/tasks")
}
function optimisticTask(client: QueryClient, id: Api.Id, patch: Api.UpdateTask) {
  const { status } = patch
  const merge = mergeFields(patch as Json)
  patchCache(
    client,
    { kind: "task", id },
    // The server makes a backlog task todo when it is pinned to the Board.
    (task) => {
      const next = merge(task)
      if (patch.pinned === true && task.status === "backlog") next.status = "todo"
      return next
    },
    status &&
      ((path, data) =>
        path.startsWith("/board") ? moveOnBoard(data as Api.Board, id, status) : data)
  )
}
export function useUpdateTask(id: Api.Id) {
  return useWrite<Api.UpdateTask, Api.Task>("PATCH", `/tasks/${id}`, {
    optimistic: (client, patch) => optimisticTask(client, id, patch),
  })
}
export function useUpdateTaskStatus() {
  return useWrite<{ id: Api.Id; status: Api.TaskStatus }, Api.Task>(
    "PATCH",
    ({ id }) => `/tasks/${id}`,
    {
      body: ({ status }) => ({ status }),
      optimistic: (client, { id, status }) => optimisticTask(client, id, { status }),
    }
  )
}
export function useDeleteTask(id: Api.Id) {
  return useDeleteDetail("tasks", id)
}
export function useCreateStep(taskId: Api.Id) {
  return useWrite<Api.CreateStep, Api.Step>("POST", `/tasks/${taskId}/steps`)
}
export function useReorderSteps(taskId: Api.Id) {
  return useWrite<Api.ReorderSteps, void>("PUT", `/tasks/${taskId}/steps/order`, {
    optimistic: (client, { step_ids }) =>
      client.setQueryData<Api.TaskDetail>(["api", `/tasks/${taskId}`], (task) =>
        task && { ...task, steps: step_ids.flatMap((id) => task.steps.filter((step) => step.id === id)) }
      ),
  })
}
export function useReorderChildren() {
  const route = (parent: Api.ParentRef) => `/${parent.kind}s/${parent.id}`
  return useWrite<{ parent: Api.ParentRef } & Api.ReorderChildren, void>(
    "PUT",
    ({ parent }) => `${route(parent)}/children/order`,
    {
      body: ({ items }) => ({ items }),
      optimistic: (client, { parent, items }) => {
        const order = (nodes: Api.TreeNode[]) =>
          items.flatMap((item) => nodes.filter((node) => node.kind === item.kind && node.id === item.id))
        // The parent's children can sit at the root of its own page or nested in an ancestor's tree.
        const walk = (nodes: Api.TreeNode[]): Api.TreeNode[] =>
          nodes.map((node) =>
            node.kind !== "project"
              ? node
              : { ...node, children: parent.kind === "project" && node.id === parent.id ? order(node.children) : walk(node.children) }
          )
        for (const [key, data] of client.getQueriesData<{ children?: Api.TreeNode[] }>({ queryKey: ["api"] })) {
          const path = String(key[1])
          if (!data?.children || !/^\/(goals|projects)\/\d+$/.test(path)) continue
          client.setQueryData(key, { ...data, children: path === route(parent) ? order(data.children) : walk(data.children) })
        }
      },
    }
  )
}
export function useUpdateStep(id: Api.Id) {
  return useWrite<Api.UpdateStep, Api.Step>("PATCH", `/steps/${id}`, {
    scope: { id: `step:${id}` },
    optimistic: optimisticUpdate("step", id),
  })
}
export function useDeleteStep(id: Api.Id) {
  return useWrite<void, void>("DELETE", `/steps/${id}`)
}
export function useCreateRoutine() {
  return useWrite<Api.CreateRoutine, Api.Routine>("POST", "/routines")
}
export function useUpdateRoutine(id: Api.Id) {
  return useWrite<Api.UpdateRoutine, Api.Routine>("PATCH", `/routines/${id}`, {
    optimistic: optimisticUpdate("routine", id),
  })
}
export function useDeleteRoutine(id: Api.Id) {
  return useDeleteDetail("routines", id)
}

function useDeleteDetail(kind: Api.CommentableKind, id: Api.Id) {
  const own = `/${kind}/${id}`
  return useWrite<void, void>("DELETE", own, {
    skipRefetch: (path) => path === own || path.startsWith(`${own}/`) || path.startsWith(`${own}?`),
  })
}

// Read hooks cache routine days filled per date, plus the derived `today`, so ticks can patch any visible day.
type Filled<T, K extends keyof T> = Omit<T, K> & Record<K, Api.DayTick[]> & { today: Api.DayTick }
export type RoutineSummaryView = Api.RoutineSummary & { today: Api.DayTick }
export type RoutineRowView = Filled<Api.RoutineRow, "week">
export type RoutineView = Filled<Api.RoutineDetail, "days">
type RailRoutineView = Filled<Api.Focus["rail"]["routines"][number], "week">
export type RoutinesView = Omit<Api.RoutinesPage, "groups"> & {
  groups: Array<{ status: Api.RoutineStatus; routines: RoutineRowView[] }>
}
export type FocusView = Omit<Api.Focus, "routines" | "rail"> & {
  routines: Array<Omit<Api.FocusRoutineGroup, "routines"> & { routines: RoutineSummaryView[] }>
  rail: Omit<Api.Focus["rail"], "routines"> & { routines: RailRoutineView[] }
}

// Pending ticks are projected by the read hooks below; this keeps the answer until the refetch lands.
function applyTick(client: QueryClient, id: Api.Id, day: Api.DayTick) {
  const swap = (tick: unknown) =>
    (tick as Api.DayTick | undefined)?.date === day.date ? day : tick
  patchCache(client, { kind: "routine", id }, (routine) => ({
    ...routine,
    ...("today" in routine && { today: swap(routine.today) }),
    ...(Array.isArray(routine.days) && { days: routine.days.map(swap) }),
    ...(Array.isArray(routine.week) && { week: routine.week.map(swap) }),
  }))
}

export function useSetTick(id: Api.Id) {
  return useWrite<Api.SetTick & { date: Api.DateStr }, Api.DayTick>(
    "PUT",
    ({ date }) => `/routines/${id}/ticks/${date}`,
    {
      mutationKey: ["tick", String(id)],
      scope: { id: `tick:${id}` },
      body: ({ value }) => ({ value }),
      applyResult: (client, day) => applyTick(client, id, day),
    }
  )
}
export function useClearTick(id: Api.Id) {
  return useWrite<{ date: Api.DateStr }, Api.DayTick>(
    "DELETE",
    ({ date }) => `/routines/${id}/ticks/${date}`,
    {
      mutationKey: ["tick", String(id)],
      scope: { id: `tick:${id}` },
      body: () => undefined,
      applyResult: (client, day) => applyTick(client, id, day),
    }
  )
}

export function useCreateLink() {
  return useWrite<Api.CreateLink, Api.Link>("POST", "/links")
}
export function useDeleteLink() {
  return useWrite<Api.Id, void>("DELETE", (id) => `/links/${id}`, {
    body: () => undefined,
    optimistic: (client, id) => {
      for (const [key, data] of client.getQueriesData<{ links?: Api.Link[] }>({ queryKey: ["api"] }))
        if (data?.links?.some((link) => link.id === id))
          client.setQueryData(key, { ...data, links: data.links.filter((link) => link.id !== id) })
    },
  })
}

export function useCreateComment(kind: Api.CommentableKind, id: Api.Id) {
  return useWrite<Api.CreateComment, Api.Comment>(
    "POST",
    `/${kind}/${id}/comments`
  )
}
export function useUpdateComment(id: Api.Id) {
  return useWrite<Api.UpdateComment, Api.Comment>("PATCH", `/comments/${id}`)
}
export function useDeleteComment(id: Api.Id) {
  return useWrite<void, void>("DELETE", `/comments/${id}`)
}
export function useCreateEnvironment() {
  return useWrite<Api.CreateEnvironment, Api.Environment>(
    "POST",
    "/environments"
  )
}
export function useUpdateEnvironment(id: Api.Id) {
  return useWrite<Api.UpdateEnvironment, Api.Environment>(
    "PATCH",
    `/environments/${id}`
  )
}
export function useDeleteEnvironment(id: Api.Id) {
  return useWrite<void, void>("DELETE", `/environments/${id}`)
}
export function useCreateBacklogList() {
  return useWrite<Api.CreateBacklogList, Api.BacklogList>(
    "POST",
    "/backlog/lists"
  )
}
export function useUpdateBacklogList(id: Api.Id) {
  return useWrite<Api.UpdateBacklogList, Api.BacklogList>(
    "PATCH",
    `/backlog/lists/${id}`
  )
}
export function useDeleteBacklogList(id: Api.Id) {
  return useWrite<void, void>("DELETE", `/backlog/lists/${id}`)
}
export function useParents(
  q: string,
  options: { kinds?: string; excludeProject?: Api.Id; enabled?: boolean } = {}
) {
  const path = withSearch("/parents", {
    q,
    kinds: options.kinds ?? "goal,project",
    exclude_project: options.excludeProject,
    limit: 20,
  })
  return useQuery({
    queryKey: ["api", path],
    queryFn: ({ signal }) => apiRequest<Api.Parents>(path, { signal }),
    enabled: options.enabled,
    placeholderData: keepPreviousData,
  })
}
/** Label suggestions, or space suggestions with `source` "/spaces". */
export function useLabels(q: string, enabled: boolean, source = "/labels") {
  const path = withSearch(source, { q, limit: 20 })
  return useQuery({
    queryKey: ["api", path],
    queryFn: ({ signal }) => apiRequest<Api.LabelOption[]>(path, { signal }),
    enabled,
    placeholderData: keepPreviousData,
  })
}
export function useMoveBacklogItem() {
  return useWrite<Api.BacklogMove, void>("POST", "/backlog/move", {
    optimistic: (client, { kind, id, list_id, index }) =>
      client.setQueryData<Api.Backlog>(["api", "/backlog"], (data) => {
        if (!data) return data
        let moved: Api.BacklogItem | undefined
        const take = (items: Api.BacklogItem[]) =>
          items.filter((item) => {
            if (item.kind !== kind || item.id !== id) return true
            moved = item
            return false
          })
        const general = take(data.general)
        const lists = data.lists.map((list) => ({ ...list, items: take(list.items) }))
        if (!moved) return data
        ;(list_id === null ? general : lists.find((list) => list.id === list_id)?.items)?.splice(index, 0, moved)
        return { general, lists }
      }),
  })
}

export function useTask(id: Api.Id, enabled = true) {
  return useRead<Api.TaskDetail>(`/tasks/${id}`, enabled)
}

function usePendingTicks() {
  return useMutationState({
    filters: { mutationKey: ["tick"], status: "pending" },
    select: (mutation) => ({
      id: Number(mutation.options.mutationKey?.[1]),
      input: mutation.state.variables as {
        date: Api.DateStr
        value?: Api.TickValue
      },
      submittedAt: mutation.state.submittedAt,
    }),
  })
}

function withTick(
  ticks: ReturnType<typeof usePendingTicks>,
  id: Api.Id,
  day: Api.DayTick,
  today: Api.DateStr,
  scheduledToday: boolean
): Api.DayTick {
  const tick = ticks.findLast(
    ({ id: routineId, input }) => routineId === id && input.date === day.date
  )
  if (!tick) return day
  const value = tick.input.value
  const stored = value === "success" || value === "fail"
  return {
    ...day,
    value: stored ? value : day.date === today && scheduledToday ? "pending" : "skip",
    ticked_at: stored ? new Date(tick.submittedAt).toISOString() : null,
  }
}

// Fill calendar cells before caching so tick mutations can update any visible day.
function fillRoutineDays(
  records: Api.TickRecord[],
  today: Api.DateStr,
  weeks: 1 | 5,
  scheduledToday: boolean
) {
  const byDate = new Map(records.map((record) => [record.date, record]))
  const current = new Date(today)
  const weekday = current.getUTCDay() || 7
  current.setUTCDate(current.getUTCDate() - (weekday - 1) - (weeks - 1) * 7)
  const days = Array.from({ length: weeks * 7 }, (): Api.DayTick => {
    const date = current.toISOString().slice(0, 10)
    current.setUTCDate(current.getUTCDate() + 1)
    return (
      byDate.get(date) ?? {
        date,
        value:
          date > today
            ? "future"
            : date === today && scheduledToday
              ? "pending"
              : "skip",
        ticked_at: null,
      }
    )
  })
  return { days, today: days.find((day) => day.date === today)! }
}

const normalizeFocus = (focus: Api.Focus): FocusView => {
  const rail = focus.rail.routines.map((row) => {
    const { days, today } = fillRoutineDays(row.week, focus.today, 1, row.scheduled_today)
    return { ...row, week: days, today }
  })
  // Focus routines are the rail's routines scheduled today.
  const todays = new Map(rail.map((row) => [row.id, row.today]))
  return {
    ...focus,
    routines: focus.routines.map((group) => ({
      ...group,
      routines: group.routines.map((row) => ({ ...row, today: todays.get(row.id)! })),
    })),
    rail: { ...focus.rail, routines: rail },
  }
}

export function useFocus(filters: { env?: Api.Id; show_done?: boolean } = {}) {
  const ticks = usePendingTicks()
  const select = (focus: FocusView) => {
    if (!ticks.length) return focus
    const scheduled = new Set(
      focus.routines.flatMap((group) => group.routines.map(({ id }) => id))
    )
    return {
      ...focus,
      routines: focus.routines.map((group) => ({
        ...group,
        routines: group.routines.map((row) => ({
          ...row,
          today: withTick(ticks, row.id, row.today, focus.today, true),
        })),
      })),
      rail: {
        ...focus.rail,
        routines: focus.rail.routines.map((row) => ({
          ...row,
          week: row.week.map((day) =>
            withTick(ticks, row.id, day, focus.today, scheduled.has(row.id))
          ),
        })),
      },
    }
  }
  return useRead<FocusView, Api.Focus>(
    withSearch("/focus", filters),
    true,
    select,
    normalizeFocus
  )
}

export function useRoutines() {
  const ticks = usePendingTicks()
  const select = (page: RoutinesView) => {
    if (!ticks.length) return page
    return {
      ...page,
      groups: page.groups.map((group) => ({
        ...group,
        routines: group.routines.map((row) => ({
          ...row,
          today: withTick(ticks, row.id, row.today, page.today, row.scheduled_today),
          week: row.week.map((day) =>
            withTick(ticks, row.id, day, page.today, row.scheduled_today)
          ),
        })),
      })),
    }
  }
  return useRead<RoutinesView, Api.RoutinesPage>("/routines", true, select, (page) => ({
    ...page,
    groups: page.groups.map((group) => ({
      ...group,
      routines: group.routines.map((row) => {
        const { days, today } = fillRoutineDays(row.week, page.today, 1, row.scheduled_today)
        return { ...row, week: days, today }
      }),
    })),
  }))
}

export function scheduledToday(routine: RoutineView) {
  const date = routine.today.date
  const weekday = (new Date(date).getUTCDay() || 7) as Api.Weekday
  const mondayIndex = (day: Api.DateStr) =>
    Math.floor((Date.parse(day) / 86_400_000 + 3) / 7)
  return (
    routine.weekdays.includes(weekday) &&
    (mondayIndex(date) - mondayIndex(routine.anchor_date)) % routine.every_n_weeks === 0
  )
}

export function useRoutine(id: Api.Id) {
  const ticks = usePendingTicks()
  // The detail carries no date, so the calendar window ends at the server's today from the sidebar.
  const serverToday = useSidebar().data?.today
  const select = (routine: RoutineView) => {
    if (!ticks.length) return routine
    const scheduled = scheduledToday(routine)
    const update = (day: Api.DayTick) =>
      withTick(
        ticks,
        id,
        day,
        routine.today.date,
        scheduled
      )
    return {
      ...routine,
      today: update(routine.today),
      days: routine.days.map(update),
    }
  }
  return useRead<RoutineView, Api.RoutineDetail>(
    `/routines/${id}`,
    Boolean(serverToday),
    select,
    (routine) => {
      const filled = fillRoutineDays(routine.days, serverToday!, 5, routine.scheduled_today)
      return { ...routine, days: filled.days, today: filled.today }
    }
  )
}
