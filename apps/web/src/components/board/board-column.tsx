import { useCallback } from "react"
import { useDraggable, useDroppable } from "@dnd-kit/core"
import { Link } from "@tanstack/react-router"
import { GripVertical, MessageSquare, Pin } from "lucide-react"
import {
  DueChip,
  ItemKey,
  KindIcon,
  LabelChips,
  SpaceChips,
  StatusSelect,
  StepSegments,
  TicketLink,
} from "@/components"
import { useListMotion } from "@/lib/motion"
import type {
  Board,
  BoardColumnId,
  Breadcrumb as Crumbs,
  DateStr,
  TaskStatus,
  TaskSummary,
} from "@/lib/api-types"

export const columnStatuses = {
  todo: ["todo"],
  in_progress: ["in_progress"],
  paused_blocked: ["paused", "blocked"],
  done_cancelled: ["done", "cancelled"],
} as const satisfies Record<BoardColumnId, readonly TaskStatus[]>

export const columnLabels: Record<BoardColumnId, string> = {
  todo: "To Do",
  in_progress: "WIP",
  paused_blocked: "Waiting",
  done_cancelled: "Resolved",
}

export function ColumnCount({ count }: { count: number }) {
  return (
    <span className="shrink-0 rounded-full bg-muted px-1.5 text-xs text-muted-foreground tabular-nums">
      {count}
    </span>
  )
}

export function BoardColumn({
  column,
  mobile,
  inactive,
  today,
  changeStatus,
  hiddenTask,
}: {
  column: Board["columns"][number]
  mobile: boolean
  inactive: boolean
  today: DateStr
  changeStatus: (status: TaskStatus, taskKey: string) => void
  /** A card just dropped elsewhere: hidden here until the move lands, so it doesn't snap back and fade out. */
  hiddenTask?: string
}) {
  const { setNodeRef, isOver } = useDroppable({ id: column.id })
  const [cards] = useListMotion()
  const ref = useCallback(
    (node: HTMLElement | null) => {
      setNodeRef(node)
      cards(node)
    },
    [setNodeRef, cards]
  )
  const statuses = columnStatuses[column.id]
  return (
    <section
      id={`board-panel-${column.id}`}
      ref={ref}
      role={mobile ? "tabpanel" : undefined}
      aria-labelledby={mobile ? `board-tab-${column.id}` : undefined}
      aria-label={mobile ? undefined : columnLabels[column.id]}
      inert={inactive}
      className={`min-h-32 w-full min-w-0 shrink-0 snap-start space-y-2 rounded-xl md:bg-sunken md:p-2 ${isOver ? "ring-2 ring-primary" : ""}`}
    >
      <h2 className="hidden items-center gap-2 px-1 py-1 text-sm font-semibold whitespace-nowrap md:flex">
        {columnLabels[column.id]}
        <ColumnCount count={column.task_count} />
      </h2>
      {column.items.map((item) => (
        <TaskCard
          key={`task-${item.task.key}`}
          task={item.task}
          crumbs={item.breadcrumb}
          today={today}
          statuses={statuses}
          changeStatus={changeStatus}
          hidden={item.task.key === hiddenTask}
        />
      ))}
      {!column.items.length && (
        <p className="px-2 py-4 text-sm text-muted-foreground">No tasks</p>
      )}
    </section>
  )
}

function TaskCard({
  task,
  crumbs,
  statuses,
  today,
  changeStatus,
  hidden,
}: {
  task: TaskSummary
  crumbs?: Crumbs
  statuses: readonly TaskStatus[]
  today: DateStr
  changeStatus: (status: TaskStatus, taskKey: string) => void
  hidden?: boolean
}) {
  const {
    attributes,
    listeners,
    setNodeRef,
    setActivatorNodeRef,
    transform,
    isDragging,
  } = useDraggable({ id: task.key, data: { name: task.name } })
  const parent = crumbs?.at(-1)
  const showDesktopStatus = statuses.length > 1
  const hasChips = task.effective_spaces.length > 0 || task.labels.length > 0
  return (
    <article
      ref={setNodeRef}
      onMouseDown={(event) => {
        if (
          window.matchMedia("(min-width: 48rem)").matches &&
          !(
            event.target instanceof Element &&
            event.target.closest("a, .status-select")
          )
        ) {
          listeners?.onMouseDown?.(event)
        }
      }}
      style={
        transform
          ? { transform: `translate3d(${transform.x}px, ${transform.y}px, 0)` }
          : undefined
      }
      className={`group relative space-y-2 rounded-lg border border-border bg-card px-2.5 py-2.5 text-card-foreground md:cursor-grab md:active:cursor-grabbing ${isDragging ? "z-20 shadow-lg" : ""} ${hidden ? "invisible" : ""}`}
    >
      <div className="space-y-1">
        <Link
          to="/tasks/$taskId"
          params={{ taskId: task.key }}
          draggable={false}
          className={`block w-fit max-w-full cursor-pointer text-sm font-medium wrap-anywhere hover:underline ${task.status === "done" || task.status === "cancelled" ? "text-muted-foreground line-through" : ""}`}
        >
          {task.name}
        </Link>
        {parent ? (
          <div className="w-fit max-w-full" title={crumbs?.map((crumb) => crumb.name).join(" › ")}>
            <TicketLink
              ticket={parent}
              className="flex items-center gap-1 text-xs text-muted-foreground hover:underline"
            >
              <KindIcon kind={parent.kind} size={13} className="shrink-0" />
              <span className="truncate">{parent.name}</span>
            </TicketLink>
          </div>
        ) : (
          <p className="text-xs text-muted-foreground">No parent</p>
        )}
      </div>
      <button
        type="button"
        ref={setActivatorNodeRef}
        {...attributes}
        onKeyDown={(event) => listeners?.onKeyDown?.(event)}
        aria-label={`Move ${task.name}`}
        className="pointer-events-none absolute top-0 right-2 hidden -translate-y-1/2 cursor-grab rounded border border-border bg-card p-px text-muted-foreground opacity-0 group-hover:pointer-events-auto group-hover:opacity-100 focus:pointer-events-auto focus:opacity-100 focus-visible:outline-2 focus-visible:outline-primary md:block"
      >
        <GripVertical size={14} aria-hidden="true" />
      </button>
      <div className={`flex min-w-0 flex-wrap items-center gap-1.5 ${showDesktopStatus || hasChips ? "" : "md:hidden"}`}>
        {showDesktopStatus && (
          <span className="max-md:hidden">
            <StatusSelect
              kind="task"
              status={task.status}
              options={statuses}
              onChange={(status) => changeStatus(status, task.key)}
            />
          </span>
        )}
        {/* No drag on mobile, so every card gets the full status list there. */}
        <span className="md:hidden">
          <StatusSelect
            kind="task"
            status={task.status}
            onChange={(status) => changeStatus(status, task.key)}
          />
        </span>
        <SpaceChips spaces={task.effective_spaces} />
        <LabelChips labels={task.labels} />
      </div>
      <div className="board-card-footer flex flex-wrap items-center gap-x-1.5 gap-y-1 text-xs whitespace-nowrap text-muted-foreground">
        <ItemKey value={task.key} />
        <StepSegments statuses={task.step_statuses} />
        <span title="Steps and subtasks complete">
          {task.progress.done}/{task.progress.total}
        </span>
        <DueChip due={task.deadline} today={today} />
        {task.comment_count > 0 && (
          <span className="inline-flex items-center gap-0.5" title="Comments">
            <MessageSquare size={12} aria-hidden="true" />{" "}
            <span className="sr-only">Comments: </span>
            {task.comment_count}
          </span>
        )}
        {task.pinned_step_count > 0 && (
          <span
            className="ml-auto inline-flex items-center gap-0.5 text-primary"
            title="Pinned steps"
          >
            <Pin size={12} aria-hidden="true" />{" "}
            <span className="sr-only">Pinned steps: </span>
            {task.pinned_step_count}
          </span>
        )}
      </div>
    </article>
  )
}
