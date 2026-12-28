import { createFileRoute, useNavigate } from "@tanstack/react-router"
import { RealmProperty } from "@/components/realms"
import { Button } from "@workspace/ui/components/button"
import { Pin } from "lucide-react"
import { DatePicker, ItemKey, LabelPicker, ParentPicker } from "@/components"
import {
  AddChild,
  Breadcrumb,
  Comments,
  Contents,
  DetailLayout,
  KindIcon,
  Links,
  MarkdownEditor,
  ProgressBar,
  PropertiesPanel,
  PropRow,
  StatusSelect,
  Title,
  useTicketRoute,
} from "@/components/detail"
import { StepChecklist } from "@/components/task/step-checklist"
import {
  useDeleteTicket,
  useEnvironments,
  useSidebar,
  useTask,
  useUpdateTask,
} from "@/lib/api"

export const Route = createFileRoute("/tasks/$taskId")({ component: TaskPage })

function TaskPage() {
  const key = Route.useParams().taskId
  const { data, error } = useTask(key)
  const task = useTicketRoute("task", data)
  const environments = useEnvironments()
  const sidebar = useSidebar()
  const update = useUpdateTask(key)
  const remove = useDeleteTicket(key)
  const navigate = useNavigate()
  if (!task) return <p className="p-5">{error?.message ?? "Loading task…"}</p>

  const status = (
    <StatusSelect
      kind="task"
      status={task.status}
      onChange={(status) => update.mutate({ status })}
    />
  )
  const boardPin = (
    <Button
      type="button"
      size="sm"
      variant={task.pinned ? "secondary" : "outline"}
      aria-pressed={task.pinned}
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
              <ItemKey value={task.key} copy />
              <Title
                key={key}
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
          key={key}
          value={task.description}
          onSave={(description) => update.mutateAsync({ description })}
        />
      }
      properties={
        <PropertiesPanel>
          <PropRow label="Status">{status}</PropRow>
          <PropRow label="Realm">
            <RealmProperty
              ticket={task}
              busy={update.isPending}
              onMove={(realm) =>
                update.mutate({ realm }, { onSuccess: (moved) => void navigate({ to: "/tasks/$taskId", params: { taskId: moved.key }, replace: true }) })
              }
            />
          </PropRow>
          <PropRow label="Board">{boardPin}</PropRow>
          <PropRow label="In Focus">
            {task.pinned_step_count
              ? `${task.pinned_step_count} pinned`
              : "Nothing pinned"}
          </PropRow>
          <PropRow label="Parent">
            <ParentPicker
              allowNone
              exclude={key}
              realm={task.realm}
              value={task.parent && (task.breadcrumb.at(-1) ?? null)}
              onChange={(parent) => update.mutate({ parent })}
              className="w-full"
            />
          </PropRow>
          <PropRow label="Deadline">
            {sidebar.data && (
              <DatePicker
                label="Deadline"
                value={task.deadline}
                today={sidebar.data.today}
                onChange={(deadline) => update.mutate({ deadline })}
              />
            )}
          </PropRow>
          <PropRow label="Labels">
            <LabelPicker inlineEdit value={task.labels} onChange={(labels) => update.mutate({ labels })} />
          </PropRow>
          <PropRow label="Spaces">
            <LabelPicker
              inlineEdit
              kind="space"
              value={task.spaces}
              inherited={task.inherited_spaces}
              onChange={(spaces) => update.mutate({ spaces })}
            />
          </PropRow>
          <PropRow label="Created">
            {new Date(task.created_at).toLocaleDateString()}
          </PropRow>
        </PropertiesPanel>
      }
      comments={<Comments key={key} ticket={key} />}
    >
      {task.children.length > 0 && (
        <div className="mb-6 max-w-sm">
          <ProgressBar progress={task.progress} />
          <p className="mt-1 text-xs text-muted-foreground">
            {task.progress.done} of {task.progress.total} done, counting subtasks
          </p>
        </div>
      )}
      {environments.data && sidebar.data ? (
        <StepChecklist
          key={key}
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
      <section aria-labelledby="task-subtasks" className="mt-8">
        <h2 className="mb-1 font-semibold" id="task-subtasks">
          Subtasks
        </h2>
        <Contents
          parent={key}
          nodes={task.children}
          empty="No subtasks yet. Add one below, or move an existing task here."
        />
        <AddChild parent={key} realm={task.realm} />
      </section>
      <Links key={`links:${key}`} owner={key} links={task.links} />
    </DetailLayout>
  )
}
