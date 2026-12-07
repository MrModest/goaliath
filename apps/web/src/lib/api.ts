import {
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

function useRead<T>(path: string, enabled = true, select?: (data: T) => T) {
  return useQuery({
    queryKey: ["api", path],
    queryFn: ({ signal }) => apiRequest<T>(path, { signal }),
    enabled,
    select,
  })
}

function useWrite<TBody, TResult>(
  method: string,
  path: string | ((body: TBody) => string),
  options?: {
    mutationKey?: string[]
    scope?: { id: string }
    body?: (input: TBody) => unknown
    awaitInvalidation?: boolean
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
    onSuccess: () => {
      const refresh = client.invalidateQueries({ queryKey: ["api"] })
      if (options?.awaitInvalidation !== false) return refresh
    },
  })
}

export function useSidebar() {
  return useRead<Api.Sidebar>("/sidebar")
}
export function useBoard(filters: { goal?: Api.Id } = {}) {
  return useRead<Api.Board>(withSearch("/board", filters))
}
export function useBacklog() {
  return useRead<Api.Backlog>("/backlog")
}
export function useGoals() {
  return useRead<Api.GoalsPage>("/goals")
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
  return useWrite<Api.UpdateGoal, Api.Goal>("PATCH", `/goals/${id}`)
}
export function useDeleteGoal(id: Api.Id) {
  return useDeleteDetail("goals", id)
}
export function useCreateProject() {
  return useWrite<Api.CreateProject, Api.Project>("POST", "/projects")
}
export function useUpdateProject(id: Api.Id) {
  return useWrite<Api.UpdateProject, Api.Project>("PATCH", `/projects/${id}`)
}
export function useDeleteProject(id: Api.Id) {
  return useDeleteDetail("projects", id)
}
export function useCreateTask() {
  return useWrite<Api.CreateTask, Api.Task>("POST", "/tasks")
}
export function useUpdateTask(id: Api.Id) {
  return useWrite<Api.UpdateTask, Api.Task>("PATCH", `/tasks/${id}`)
}
export function useUpdateTaskStatus() {
  return useWrite<{ id: Api.Id; status: Api.TaskStatus }, Api.Task>(
    "PATCH",
    ({ id }) => `/tasks/${id}`,
    { mutationKey: ["task-status"], body: ({ status }) => ({ status }) }
  )
}
export function useDeleteTask(id: Api.Id) {
  return useDeleteDetail("tasks", id)
}
export function useCreateStep(taskId: Api.Id) {
  return useWrite<Api.CreateStep, Api.Step>("POST", `/tasks/${taskId}/steps`)
}
export function useReorderSteps(taskId: Api.Id) {
  return useWrite<Api.ReorderSteps, void>("PUT", `/tasks/${taskId}/steps/order`)
}
export function useUpdateStep(id: Api.Id) {
  return useWrite<Api.UpdateStep, Api.Step>("PATCH", `/steps/${id}`, {
    mutationKey: ["step", String(id)],
    scope: { id: `step:${id}` },
  })
}
export function useDeleteStep(id: Api.Id) {
  return useWrite<void, void>("DELETE", `/steps/${id}`)
}
export function useCreateRoutine() {
  return useWrite<Api.CreateRoutine, Api.Routine>("POST", "/routines")
}
export function useUpdateRoutine(id: Api.Id) {
  return useWrite<Api.UpdateRoutine, Api.Routine>("PATCH", `/routines/${id}`)
}
export function useDeleteRoutine(id: Api.Id) {
  return useDeleteDetail("routines", id)
}

function useDeleteDetail(kind: Api.CommentableKind, id: Api.Id) {
  // Leave the deleted item's route before its active detail queries can retry a 404.
  return useWrite<void, void>("DELETE", `/${kind}/${id}`, { awaitInvalidation: false })
}

export function useSetTick(id: Api.Id) {
  return useWrite<Api.SetTick & { date: Api.DateStr }, Api.DayTick>(
    "PUT",
    ({ date }) => `/routines/${id}/ticks/${date}`,
    {
      mutationKey: ["tick", String(id)],
      scope: { id: `tick:${id}` },
      body: ({ value }) => ({ value }),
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
    }
  )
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
export function useMoveBacklogItem() {
  return useWrite<Api.BacklogMove, void>("POST", "/backlog/move")
}

// Project pending writes over server data so a failed write cannot roll back a concurrent edit.
function usePendingStepStatuses() {
  const pending = useMutationState({
    filters: { mutationKey: ["step"], status: "pending" },
    select: (mutation) =>
      [
        Number(mutation.options.mutationKey?.[1]),
        (mutation.state.variables as Api.UpdateStep).status,
      ] as const,
  })
  return new Map(pending.filter(([, status]) => status !== undefined))
}

function withStepStatuses<T extends Api.Step>(
  steps: T[],
  statuses: ReturnType<typeof usePendingStepStatuses>
) {
  return steps.map((step) => {
    const status = statuses.get(step.id)
    return status ? { ...step, status } : step
  })
}

function isComplete(status: Api.StepStatus) {
  return status === "done" || status === "skip"
}

export function useTask(id: Api.Id, enabled = true) {
  const statuses = usePendingStepStatuses()
  return useRead<Api.TaskDetail>(`/tasks/${id}`, enabled, (task) => {
    if (!statuses.size) return task
    const steps = withStepStatuses(task.steps, statuses)
    return {
      ...task,
      steps,
      progress: {
        done: steps.filter((step) => isComplete(step.status)).length,
        total: steps.length,
      },
      pinned_step_count: steps.filter(
        (step) => step.pinned && !isComplete(step.status)
      ).length,
    }
  })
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
  clearValue: Api.EffectiveTick = day.date === today ? "pending" : "skipped"
): Api.DayTick {
  const tick = ticks.findLast(
    ({ id: routineId, input }) => routineId === id && input.date === day.date
  )
  if (!tick) return day
  return {
    ...day,
    value:
      tick.input.value ?? (day.ticked_at === null ? day.value : clearValue),
    manual: !!tick.input.value && day.date < today,
    ticked_at: tick.input.value
      ? new Date(tick.submittedAt).toISOString()
      : null,
  }
}

export function useFocus(filters: { env?: Api.Id; show_done?: boolean } = {}) {
  const statuses = usePendingStepStatuses()
  const ticks = usePendingTicks()
  return useRead<Api.Focus>(withSearch("/focus", filters), true, (focus) => {
    if (!statuses.size && !ticks.length) return focus
    const groups = (rows: Api.FocusTaskGroup[]) =>
      rows.map((row) => {
        const steps = withStepStatuses(row.steps, statuses)
        const doneDelta = steps.reduce(
          (delta, step, index) =>
            delta +
            Number(isComplete(step.status)) -
            Number(isComplete(row.steps[index].status)),
          0
        )
        return {
          ...row,
          steps,
          task: {
            ...row.task,
            progress: {
              ...row.task.progress,
              done: row.task.progress.done + doneDelta,
            },
          },
        }
      })
    return {
      ...focus,
      due: groups(focus.due),
      pinned: groups(focus.pinned),
      routines: focus.routines.map((group) => ({
        ...group,
        routines: group.routines.map((row) => ({
          ...row,
          today: withTick(ticks, row.id, row.today, focus.today),
        })),
      })),
      rail: {
        ...focus.rail,
        routines: focus.rail.routines.map((row) => ({
          ...row,
          week: row.week.map((day) =>
            withTick(ticks, row.id, day, focus.today)
          ),
        })),
      },
    }
  })
}

export function useRoutines() {
  const ticks = usePendingTicks()
  return useRead<Api.RoutinesPage>("/routines", true, (page) => {
    if (!ticks.length) return page
    return {
      ...page,
      groups: page.groups.map((group) => ({
        ...group,
        routines: group.routines.map((row) => ({
          ...row,
          today: withTick(
            ticks,
            row.id,
            row.today,
            page.today,
            row.scheduled_today && row.status === "building"
              ? "pending"
              : "skipped"
          ),
          week: row.week.map((day) =>
            day.date === page.today
              ? withTick(
                  ticks,
                  row.id,
                  day,
                  page.today,
                  row.scheduled_today && row.status === "building"
                    ? "pending"
                    : "skipped"
                )
              : withTick(ticks, row.id, day, page.today)
          ),
        })),
      })),
    }
  })
}

function clearedTick(
  routine: Api.RoutineDetail,
  date: Api.DateStr
): Api.EffectiveTick {
  if (date > routine.today.date) return "future"
  const day = Date.parse(date) / 86_400_000
  const anchor = Date.parse(routine.anchor_date) / 86_400_000
  const week = (epochDay: number) => Math.floor((epochDay + 3) / 7)
  const weekday = (new Date(date).getUTCDay() || 7) as Api.Weekday
  // shortcut: creation-day comparison uses UTC until the API exposes the server-local date.
  if (
    routine.status !== "building" ||
    !routine.weekdays.includes(weekday) ||
    (week(day) - week(anchor)) % routine.every_n_weeks !== 0 ||
    date < routine.created_at.slice(0, 10)
  )
    return "skipped"
  return date === routine.today.date ? "pending" : "missed"
}

export function useRoutine(id: Api.Id) {
  const ticks = usePendingTicks()
  return useRead<Api.RoutineDetail>(`/routines/${id}`, true, (routine) => {
    if (!ticks.length) return routine
    const update = (day: Api.DayTick) =>
      withTick(
        ticks,
        id,
        day,
        routine.today.date,
        clearedTick(routine, day.date)
      )
    return {
      ...routine,
      today: update(routine.today),
      days: routine.days.map(update),
    }
  })
}
