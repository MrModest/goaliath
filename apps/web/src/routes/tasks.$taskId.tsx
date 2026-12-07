import { createFileRoute } from "@tanstack/react-router"
import { Button } from "@workspace/ui/components/button"
import { Pin } from "lucide-react"
import { EnvChip } from "@/components"
import {
  Breadcrumb,
  Comments,
  DetailLayout,
  KindIcon,
  MarkdownEditor,
  PropertiesPanel,
  PropRow,
  StatusSelect,
  Title,
} from "@/components/detail"
import { ParentSelect } from "@/components/routine/parent-select"
import { StepChecklist } from "@/components/task/step-checklist"
import {
  useDeleteTask,
  useEnvironments,
  useSidebar,
  useTask,
  useUpdateTask,
} from "@/lib/api"

export const Route = createFileRoute("/tasks/$taskId")({ component: TaskPage })

function TaskPage() {
  const id = Number(Route.useParams().taskId)
  const { data: task, error } = useTask(id)
  const environments = useEnvironments()
  const sidebar = useSidebar()
  const update = useUpdateTask(id)
  const remove = useDeleteTask(id)
  if (!task) return <p className="p-5">{error?.message ?? "Loading task…"}</p>

  const status = (
    <StatusSelect
      kind="task"
      status={task.status}
      disabled={update.isPending}
      onChange={(status) => update.mutate({ status })}
    />
  )
  const boardPin = (
    <Button
      type="button"
      size="sm"
      variant={task.pinned ? "secondary" : "outline"}
      aria-pressed={task.pinned}
      disabled={update.isPending}
      onClick={() => update.mutate({ pinned: !task.pinned })}
    >
      <Pin fill={task.pinned ? "currentColor" : "none"} aria-hidden="true" />
      {task.pinned ? "On the Board" : "Pin to Board"}
    </Button>
  )

  return (
    <DetailLayout
      deletion={{
        kind: "task",
        name: task.name,
        parent: task.parent,
        mutation: remove,
      }}
      mobilePropertiesLast
      breadcrumb={<Breadcrumb items={task.breadcrumb} />}
      header={
        <>
          <div className="flex flex-wrap items-center justify-between gap-3">
            <div className="flex flex-wrap items-center gap-2.5">
              <KindIcon kind="task" size={24} />
              <Title
                key={id}
                name={task.name}
                onSave={(name) => update.mutateAsync({ name })}
              />
              {status}
            </div>
            {boardPin}
          </div>
          {update.error && (
            <p className="field-error" role="alert">
              {update.error.message}
            </p>
          )}
        </>
      }
      description={
        <MarkdownEditor
          key={id}
          value={task.description}
          onSave={(description) => update.mutateAsync({ description })}
        />
      }
      properties={
        <PropertiesPanel>
          <PropRow label="Status">{status}</PropRow>
          <PropRow label="Board">{boardPin}</PropRow>
          <PropRow label="In Focus">
            {task.pinned_step_count
              ? `${task.pinned_step_count} pinned`
              : "Nothing pinned"}
          </PropRow>
          <PropRow label="Parent">
            <span className="block max-w-40">
              <ParentSelect
                label="Parent"
                optional
                value={task.parent}
                disabled={update.isPending}
                onChange={(parent) => update.mutate({ parent })}
              />
            </span>
          </PropRow>
          <PropRow label="Deadline">
            <span className="flex items-center gap-1">
              <input
                type="date"
                className="field-control"
                aria-label="Deadline"
                value={task.deadline ?? ""}
                disabled={update.isPending}
                onChange={(event) =>
                  update.mutate({ deadline: event.currentTarget.value || null })
                }
              />
              {task.deadline && (
                <button
                  type="button"
                  className="text-action"
                  disabled={update.isPending}
                  onClick={() => update.mutate({ deadline: null })}
                >
                  Clear
                </button>
              )}
            </span>
          </PropRow>
          <PropRow label="Task environments">
            <span className="flex flex-wrap justify-end gap-1">
              {task.environment_ids.length
                ? task.environment_ids.map((id) => (
                    <EnvChip
                      key={id}
                      environment={environments.data?.find(
                        (env) => env.id === id
                      )}
                      showName
                    />
                  ))
                : "—"}
            </span>
          </PropRow>
          <PropRow label="Created">
            {new Date(task.created_at).toLocaleDateString()}
          </PropRow>
        </PropertiesPanel>
      }
      comments={<Comments key={id} kind="tasks" id={id} />}
    >
      {environments.data && sidebar.data ? (
        <StepChecklist
          key={id}
          task={task}
          environments={environments.data}
          today={sidebar.data.today}
        />
      ) : (
        <p className="text-sm text-muted-foreground">
          {environments.error?.message ??
            sidebar.error?.message ??
            "Loading steps…"}
        </p>
      )}
    </DetailLayout>
  )
}
