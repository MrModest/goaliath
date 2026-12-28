import { useState } from "react"
import { createFileRoute, Link, useNavigate } from "@tanstack/react-router"
import { ChevronRight } from "lucide-react"
import { Button } from "@workspace/ui/components/button"
import { ItemKey, KindIcon, LabelChips, LabelPicker, PinButton, ProgressBar, SpaceChips, StatusBadge } from "@/components"
import { RealmField } from "@/components/realms"
import { useRealm } from "@/lib/realm"
import { useCreateGoal, useGoals, useUpdateGoal, useUpdateTask } from "@/lib/api"
import type { GoalRow, GoalStatus, TaskSummary } from "@/lib/api-types"

export const Route = createFileRoute("/goals/")({ component: GoalsPage })

const openGroups: GoalStatus[] = ["in_progress", "formalized", "backlog", "paused", "blocked"]

function GoalsPage() {
  const { data, error, dataUpdatedAt } = useGoals()
  const [open, setOpen] = useState(false)
  const group = (status: GoalStatus) =>
    data?.groups.find((g) => g.status === status)?.goals ?? []
  const closed = [...group("done"), ...group("cancelled")]

  return (
    <main className="mx-auto max-w-6xl md:p-8">
      <div className="mb-6 flex items-center justify-between">
        <h1 className="text-2xl font-bold">Goals</h1>
        <Button size="lg" onClick={() => setOpen(true)}>
          + Goal
        </Button>
      </div>
      {open && <NewGoal close={() => setOpen(false)} />}
      {error && <p className="field-error" role="alert">{String(error)}</p>}
      {!data && !error && <p className="empty-state">Loading goals…</p>}
      {data && !data.groups.some((g) => g.goals.length) && !data.no_goal.length && (
        <p className="empty-state">No goals yet. Create one to get started.</p>
      )}
      <div className="table-head hidden grid-cols-[minmax(0,2fr)_150px_minmax(0,1fr)_100px_40px] gap-3 md:grid">
        <span>Goal</span>
        <span>Progress</span>
        <span>Contents</span>
        <span>Last activity</span>
        <span className="text-center">Pin</span>
      </div>
      {openGroups
        .filter((status) => group(status).length)
        .map((status) => (
          <section key={status} className="mb-5">
            <h2 className="group-heading">
              <StatusBadge status={status} />
              <span>{group(status).length}</span>
            </h2>
            {group(status).map((goal) => (
              <Goal key={goal.key} goal={goal} dataUpdatedAt={dataUpdatedAt} />
            ))}
          </section>
        ))}
      {!!data?.no_goal.length && (
        <section className="mb-5">
          <h2 className="group-heading">
            <span>No goal</span>
            <span>{data.no_goal.length}</span>
          </h2>
          {data.no_goal.map((task) => (
            <GoallessTask key={task.key} task={task} />
          ))}
        </section>
      )}
      {closed.length > 0 && (
        <details className="group/closed">
          <summary className="group-heading cursor-pointer list-none">
            <ChevronRight size={14} className="text-muted-foreground transition-transform group-open/closed:rotate-90" />
            <StatusBadge status="done" />
            <StatusBadge status="cancelled" />
            <span>{closed.length}</span>
          </summary>
          {closed.map((goal) => (
            <Goal key={goal.key} goal={goal} dataUpdatedAt={dataUpdatedAt} />
          ))}
        </details>
      )}
    </main>
  )
}

function NewGoal({ close }: { close: () => void }) {
  const create = useCreateGoal()
  const navigate = useNavigate()
  const [name, setName] = useState("")
  const [labels, setLabels] = useState<string[]>([])
  return (
    <div
      className="fixed inset-0 z-50 grid place-items-center bg-black/60 p-4"
      onKeyDown={(e) => {
        if (e.key === "Escape") close()
      }}
    >
      <form
        className="w-full max-w-sm space-y-4 rounded-lg border border-border bg-popover p-5 text-sm shadow-2xl"
        onSubmit={async (e) => {
          e.preventDefault()
          if (!name.trim() || create.isPending) return
          try {
            const realm = String(new FormData(e.currentTarget).get("realm"))
            const goal = await create.mutateAsync({ name: name.trim(), labels, realm })
            close()
            void navigate({ to: "/goals/$goalId", params: { goalId: goal.key } })
          } catch {
            // The mutation error is shown below.
          }
        }}
      >
        <h2 className="text-lg font-semibold">New goal</h2>
        <label className="block space-y-1">
          <span>Name</span>
          <input
            className="field-control"
            value={name}
            onChange={(e) => setName(e.target.value)}
            required
            autoFocus
          />
        </label>
        <RealmChoice />
        <div className="space-y-1">
          <span>Labels</span>
          <LabelPicker value={labels} onChange={setLabels} />
        </div>
        {create.error && <p className="field-error" role="alert">{create.error.message}</p>}
        <div className="flex justify-end gap-2">
          <Button type="button" size="lg" variant="ghost" onClick={close}>
            Cancel
          </Button>
          <Button type="submit" size="lg" disabled={create.isPending || !name.trim()}>
            Create goal
          </Button>
        </div>
      </form>
    </div>
  )
}

/** In All realms the user picks the new goal's realm; otherwise it goes into the current one. */
function RealmChoice() {
  const realm = useRealm()
  return realm ? (
    <RealmField />
  ) : (
    <label className="block space-y-1">
      <span>Realm</span>
      <RealmField />
    </label>
  )
}

function Goal({ goal, dataUpdatedAt }: { goal: GoalRow; dataUpdatedAt: number }) {
  const update = useUpdateGoal(goal.key)
  const days = Math.max(
    0,
    Math.floor((dataUpdatedAt - Date.parse(goal.last_activity)) / 86_400_000)
  )
  return (
    <div className="list-row grid grid-cols-[minmax(0,1fr)_110px_32px] items-center gap-3 md:grid-cols-[minmax(0,2fr)_150px_minmax(0,1fr)_100px_40px]">
      <div className="min-w-0">
        <div className="flex min-w-0 flex-wrap items-center gap-2">
          <Link
            className="flex min-w-0 items-center gap-2 font-medium hover:underline"
            to="/goals/$goalId"
            params={{ goalId: goal.key }}
          >
            <KindIcon kind="goal" />
            <ItemKey value={goal.key} />
            <span className="truncate">{goal.name}</span>
          </Link>
          <SpaceChips spaces={goal.spaces} />
          <LabelChips labels={goal.labels} max={2} />
        </div>
      </div>
      <ProgressBar progress={goal.progress} />
      <span className="hidden truncate text-xs text-muted-foreground md:block">
        {goal.contents.tasks} tasks · {goal.contents.routines} routines
      </span>
      <span className="hidden text-xs text-muted-foreground md:block">
        {days === 0 ? "Today" : `${days}d ago`}
      </span>
      <span className="flex justify-center">
        <PinButton pinned={goal.pinned} onChange={(pinned) => update.mutate({ pinned })} />
      </span>
    </div>
  )
}

/** A top-level task with subtasks: a tree outside every goal. Its pin is the Board pin. */
function GoallessTask({ task }: { task: TaskSummary }) {
  const update = useUpdateTask(task.key)
  return (
    <div className="list-row grid grid-cols-[minmax(0,1fr)_110px_32px] items-center gap-3 md:grid-cols-[minmax(0,2fr)_150px_minmax(0,1fr)_100px_40px]">
      <div className="flex min-w-0 flex-wrap items-center gap-2">
        <Link
          className="flex min-w-0 items-center gap-2 font-medium hover:underline"
          to="/tasks/$taskId"
          params={{ taskId: task.key }}
        >
          <KindIcon kind="task" />
          <ItemKey value={task.key} />
          <span className="truncate">{task.name}</span>
        </Link>
        <SpaceChips spaces={task.spaces} />
        <LabelChips labels={task.labels} max={2} />
      </div>
      <ProgressBar progress={task.progress} />
      <span className="hidden md:block">
        <StatusBadge status={task.status} />
      </span>
      <span className="hidden md:block" />
      <span className="flex justify-center">
        <PinButton pinned={task.pinned} onChange={(pinned) => update.mutate({ pinned })} />
      </span>
    </div>
  )
}
