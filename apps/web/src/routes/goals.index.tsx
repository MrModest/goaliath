import { useState } from "react"
import { createFileRoute, Link, useNavigate } from "@tanstack/react-router"
import { ChevronRight } from "lucide-react"
import { Button } from "@workspace/ui/components/button"
import { KindIcon, PinButton, ProgressBar, StatusBadge } from "@/components"
import { colorOptions } from "@/components/kind-icon"
import { OptionSelect } from "@/components/pickers"
import { useCreateGoal, useGoals, useUpdateGoal } from "@/lib/api"
import type { GoalColor, GoalRow, GoalStatus } from "@/lib/api-types"

export const Route = createFileRoute("/goals/")({ component: GoalsPage })

const openGroups: GoalStatus[] = ["in_progress", "formalized", "draft", "paused", "blocked"]

function GoalsPage() {
  const { data, error } = useGoals()
  const [open, setOpen] = useState(false)
  const group = (status: GoalStatus) =>
    data?.groups.find((g) => g.status === status)?.goals ?? []
  const closed = [...group("done"), ...group("cancelled")]

  return (
    <main className="mx-auto max-w-6xl p-5 md:p-8">
      <div className="mb-6 flex items-center justify-between">
        <h1 className="text-2xl font-bold">Goals</h1>
        <Button size="lg" onClick={() => setOpen(true)}>
          + Goal
        </Button>
      </div>
      {open && <NewGoal close={() => setOpen(false)} />}
      {error && <p className="field-error" role="alert">{String(error)}</p>}
      {!data && !error && <p className="empty-state">Loading goals…</p>}
      {data && !data.groups.some((g) => g.goals.length) && (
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
              <Goal key={goal.id} goal={goal} />
            ))}
          </section>
        ))}
      {closed.length > 0 && (
        <details className="group/closed">
          <summary className="group-heading cursor-pointer list-none">
            <ChevronRight size={14} className="text-muted-foreground transition-transform group-open/closed:rotate-90" />
            <StatusBadge status="done" />
            <StatusBadge status="cancelled" />
            <span>{closed.length}</span>
          </summary>
          {closed.map((goal) => (
            <Goal key={goal.id} goal={goal} />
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
  const [color, setColor] = useState<GoalColor>("blue")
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
            const goal = await create.mutateAsync({ name: name.trim(), color })
            close()
            void navigate({ to: "/goals/$goalId", params: { goalId: String(goal.id) } })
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
        <div className="space-y-1">
          <span>Color</span>
          <OptionSelect
            label="Goal color"
            heading="Color"
            value={color}
            options={colorOptions}
            onChange={(next) => setColor(next as GoalColor)}
            className="w-full"
          />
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

function Goal({ goal }: { goal: GoalRow }) {
  const update = useUpdateGoal(goal.id)
  const days = Math.max(0, Math.floor((Date.now() - Date.parse(goal.last_activity)) / 86400000))
  return (
    <div className="list-row grid grid-cols-[minmax(0,1fr)_110px_32px] items-center gap-3 md:grid-cols-[minmax(0,2fr)_150px_minmax(0,1fr)_100px_40px]">
      <div className="min-w-0">
        <Link
          className="flex items-center gap-2 font-medium hover:underline"
          to="/goals/$goalId"
          params={{ goalId: String(goal.id) }}
        >
          <KindIcon kind="goal" color={goal.color} />
          <span className="truncate">{goal.name}</span>
        </Link>
        {goal.pinned_projects.length > 0 && (
          <p className="mt-0.5 ml-6 hidden truncate text-xs text-muted-foreground md:block">
            Pinned inside: {goal.pinned_projects.map((p) => p.name).join(", ")}
          </p>
        )}
      </div>
      <ProgressBar progress={goal.progress} />
      <span className="hidden truncate text-xs text-muted-foreground md:block">
        {goal.contents.projects} projects · {goal.contents.routines} routines ·{" "}
        {goal.contents.tasks} tasks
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
