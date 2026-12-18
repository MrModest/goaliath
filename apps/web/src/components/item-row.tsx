import { Link } from "@tanstack/react-router"
import { toast } from "sonner"
import { Breadcrumb, ItemKey, KindIcon, LabelChips, PinButton, SpaceChips, StatusSelect } from "@/components"
import { useUpdateProject, useUpdateTask } from "@/lib/api"
import type { BacklogItem, TaskStatus } from "@/lib/api-types"

export function ItemRowContent({ item, disabled }: { item: BacklogItem; disabled?: boolean }) {
  const task = useUpdateTask(item.id)
  const project = useUpdateProject(item.id)
  const params = String(item.id)

  return (
    <>
      <div className="flex min-w-0 flex-wrap items-center gap-2">
        <KindIcon kind={item.kind} className="shrink-0" />
        <ItemKey value={item.key} />
        {item.kind === "task" ? (
          <Link
            to="/tasks/$taskId"
            params={{ taskId: params }}
            className="wrap-anywhere hover:underline"
          >
            {item.name}
          </Link>
        ) : (
          <Link
            to="/projects/$projectId"
            params={{ projectId: params }}
            className="wrap-anywhere hover:underline"
          >
            {item.name}
          </Link>
        )}
        <SpaceChips spaces={item.effective_spaces} />
        <LabelChips labels={item.labels} max={2} />
      </div>
      <div className="col-span-3 row-start-2 min-w-0 wrap-anywhere md:col-span-1 md:row-auto">
        {item.breadcrumb.length ? (
          <Breadcrumb items={item.breadcrumb} />
        ) : (
          <span className="text-xs text-muted-foreground">
            No goal or project
          </span>
        )}
      </div>
      <div className="col-start-2 row-start-1 md:col-auto md:row-auto">
        {item.kind === "task" ? (
          <StatusSelect
            kind="task"
            status={item.status as TaskStatus}
            disabled={disabled}
            onChange={(status) =>
              task.mutate(
                { status },
                { onError: (error) => toast.error(error.message) }
              )
            }
          />
        ) : (
          <StatusSelect
            kind="project"
            status={item.status}
            disabled={disabled}
            onChange={(status) =>
              project.mutate(
                { status },
                { onError: (error) => toast.error(error.message) }
              )
            }
          />
        )}
      </div>
      {item.kind === "task" && (
        <div className="col-start-3 row-start-1 md:col-auto md:row-auto">
          <PinButton
            pinned={item.pinned}
            onChange={(pinned) =>
              task.mutate(
                { pinned },
                { onError: (error) => toast.error(error.message) }
              )
            }
          />
        </div>
      )}
    </>
  )
}
