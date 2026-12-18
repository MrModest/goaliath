import { createFileRoute, Link } from "@tanstack/react-router"
import { ItemKey, LabelPicker } from "@/components"
import {
  AddChild,
  Comments,
  Contents,
  DetailLayout,
  KindIcon,
  Links,
  MarkdownEditor,
  PinButton,
  ProgressBar,
  PropertiesPanel,
  PropRow,
  StatusSelect,
  Title,
} from "@/components/detail"
import { useDeleteGoal, useGoal, useUpdateGoal } from "@/lib/api"

export const Route = createFileRoute("/goals/$goalId")({ component: GoalPage })

function GoalPage() {
  const id = Number(Route.useParams().goalId)
  const { data: goal, error } = useGoal(id)
  const update = useUpdateGoal(id)
  const remove = useDeleteGoal(id)
  if (!goal)
    return <p className="p-8 text-sm text-muted-foreground">{error ? String(error) : "Loading…"}</p>

  const status = (
    <StatusSelect
      kind="goal"
      status={goal.status}
      onChange={(status) => update.mutate({ status })}
    />
  )
  const pin = (
    <PinButton
      pinned={goal.pinned}
      onChange={(pinned) => update.mutate({ pinned })}
    />
  )

  return (
    <DetailLayout
      deletion={{ kind: "goal", name: goal.name, mutation: remove }}
      breadcrumb={
        <nav className="breadcrumb" aria-label="Breadcrumb">
          <Link to="/goals">Goals</Link>
        </nav>
      }
      header={
        <div className="flex flex-wrap items-center gap-2.5">
          <KindIcon kind="goal" size={24} />
          <ItemKey value={goal.key} copy />
          <Title
            key={id}
            name={goal.name}
            onSave={(name) => update.mutateAsync({ name })}
          />
          {status}
          <span title="Pin to sidebar">{pin}</span>
          {update.error && (
            <p className="field-error w-full" role="alert">
              {update.error.message}
            </p>
          )}
        </div>
      }
      description={
        <MarkdownEditor
          key={id}
          value={goal.description}
          onSave={(description) => update.mutateAsync({ description })}
        />
      }
      properties={
        <PropertiesPanel>
          <PropRow label="Status">{status}</PropRow>
          <PropRow label="Sidebar pin">{pin}</PropRow>
          <PropRow label="Labels">
            <LabelPicker inlineEdit value={goal.labels} onChange={(labels) => update.mutate({ labels })} />
          </PropRow>
          <PropRow label="Spaces">
            <LabelPicker
              inlineEdit
              kind="space"
              value={goal.spaces}
              inherited={goal.inherited_spaces}
              onChange={(spaces) => update.mutate({ spaces })}
            />
          </PropRow>
          <PropRow label="Created">
            {new Date(goal.created_at).toLocaleDateString()}
          </PropRow>
        </PropertiesPanel>
      }
      comments={<Comments key={id} kind="goals" id={id} />}
    >
      <div className="mb-6 max-w-sm">
        <ProgressBar progress={goal.progress} />
        <p className="mt-1 text-xs text-muted-foreground">
          {goal.progress.done} of {goal.progress.total} items done
        </p>
      </div>
      <Contents parent={{ kind: "goal", id }} nodes={goal.children} folded />
      <AddChild parent={{ kind: "goal", id }} allowRoutine />
      <Links owner={{ kind: "goal", id }} links={goal.links} />
    </DetailLayout>
  )
}
