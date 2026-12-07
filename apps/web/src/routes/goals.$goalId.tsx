import { createFileRoute, Link } from "@tanstack/react-router"
import {
  AddChild,
  Comments,
  Contents,
  DetailLayout,
  KindIcon,
  MarkdownEditor,
  PinButton,
  ProgressBar,
  StatusSelect,
  Title,
} from "@/components/detail"
import { useDeleteGoal, useGoal, useUpdateGoal } from "@/lib/api"
import { goalColors } from "@/components/kind-icon"
import type { GoalColor } from "@/lib/api-types"

export const Route = createFileRoute("/goals/$goalId")({ component: GoalPage })
function GoalPage() {
  const id = Number(Route.useParams().goalId),
    { data: goal, error } = useGoal(id),
    update = useUpdateGoal(id)
  const remove = useDeleteGoal(id)
  if (!goal) return <p className="p-8">{error ? String(error) : "Loading…"}</p>
  return (
    <DetailLayout
      deletion={{ kind: "goal", name: goal.name, mutation: remove }}
      breadcrumb={<Link to="/goals">Goals ›</Link>}
      header={
        <div className="flex flex-wrap items-center gap-3">
          <KindIcon kind="goal" color={goal.color} size={24} />
          <Title
            name={goal.name}
            onSave={(name) => update.mutateAsync({ name })}
          />
          <StatusSelect
            kind="goal"
            status={goal.status}
            onChange={(status) => update.mutate({ status })}
          />
          <PinButton
            pinned={goal.pinned}
            onChange={(pinned) => update.mutate({ pinned })}
          />
          <label className="flex items-center gap-2 text-sm">
            Color
            <select
              className="field-control capitalize"
              value={goal.color}
              disabled={update.isPending}
              onChange={(event) =>
                update.mutate({ color: event.currentTarget.value as GoalColor })
              }
            >
              {goalColors.map((color) => (
                <option key={color} value={color}>
                  {color}
                </option>
              ))}
            </select>
          </label>
          {update.error && (
            <p className="field-error" role="alert">
              {update.error.message}
            </p>
          )}
        </div>
      }
      description={
        <MarkdownEditor
          value={goal.description}
          onSave={(description) => update.mutateAsync({ description })}
        />
      }
      comments={<Comments kind="goals" id={id} />}
      commentsRight
    >
      <div className="mb-6 max-w-sm">
        <ProgressBar progress={goal.progress} />
        <p className="text-sm text-muted-foreground">
          {goal.progress.done} of {goal.progress.total} items done
        </p>
      </div>
      <Contents nodes={goal.children} />
      <AddChild parent={{ kind: "goal", id }} allowRoutine />
    </DetailLayout>
  )
}
