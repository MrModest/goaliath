import { useCallback } from "react"
import { useDraggable, useDroppable } from "@dnd-kit/core"
import { Link } from "@tanstack/react-router"
import { GripVertical, MessageSquare, Pin } from "lucide-react"
import {
  Breadcrumb,
  DueChip,
  ItemKey,
  KindIcon,
  LabelChips,
  SpaceChips,
  StatusBadge,
  StatusSelect,
  StepSegments,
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
  changeStatus: (status: TaskStatus, taskId: number) => void
  /** A card just dropped elsewhere: hidden here until the move lands, so it doesn't snap back and fade out. */
  hiddenTask?: number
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
      {column.items.map((item) =>
        item.kind === "task" ? (
          <TaskCard
            key={`task-${item.task.id}`}
            task={item.task}
            crumbs={item.breadcrumb}
            today={today}
            statuses={statuses}
            changeStatus={changeStatus}
            hidden={item.task.id === hiddenTask}
          />
        ) : (
          <ProjectCard
            key={`project-${item.project.id}`}
            item={item}
            today={today}
            statuses={statuses}
            changeStatus={changeStatus}
            hiddenTask={hiddenTask}
          />
        )
      )}
      {!column.items.length && (
        <p className="px-2 py-4 text-sm text-muted-foreground">No tasks</p>
      )}
    </section>
  )
}

function ProjectCard({
  item,
  today,
  statuses,
  changeStatus,
  hiddenTask,
}: {
  item: Extract<Board["columns"][number]["items"][number], { kind: "project" }>
  today: DateStr
  statuses: readonly TaskStatus[]
  changeStatus: (status: TaskStatus, taskId: number) => void
  hiddenTask?: number
}) {
  const [tasks] = useListMotion()
  return (
    <div
      ref={tasks}
      className="space-y-2 rounded-xl border border-primary/25 bg-primary/7 p-2"
    >
      <div className="space-y-0.5 px-0.5">
        <div className="flex flex-wrap items-center justify-between gap-1">
          <Link
            to="/projects/$projectId"
            params={{ projectId: String(item.project.id) }}
            className="flex min-w-0 items-center gap-1.5 text-sm font-semibold wrap-anywhere hover:underline"
          >
            <KindIcon kind="project" />
            <ItemKey value={item.project.key} />
            {item.project.name}
          </Link>
          <StatusBadge status={item.project.status} />
        </div>
        <Breadcrumb items={item.breadcrumb} />
      </div>
      {item.tasks.map((task) => (
        <TaskCard
          key={task.id}
          task={task}
          today={today}
          statuses={statuses}
          changeStatus={changeStatus}
          hidden={task.id === hiddenTask}
        />
      ))}
    </div>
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
  changeStatus: (status: TaskStatus, taskId: number) => void
  hidden?: boolean
}) {
  const {
    attributes,
    listeners,
    setNodeRef,
    setActivatorNodeRef,
    transform,
    isDragging,
  } = useDraggable({ id: task.id, data: { name: task.name } })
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
      className={`relative space-y-2 rounded-lg border border-border bg-card px-2.5 py-2.5 text-card-foreground md:cursor-grab md:active:cursor-grabbing ${isDragging ? "z-20 shadow-lg" : ""} ${hidden ? "invisible" : ""}`}
    >
      {crumbs &&
        (crumbs.length ? (
          <Breadcrumb items={crumbs} />
        ) : (
          <p className="text-xs text-muted-foreground">No goal or project</p>
        ))}
      <div className="flex items-start gap-1.5">
        <KindIcon kind="task" className="mt-0.5 shrink-0" />
        <Link
          to="/tasks/$taskId"
          params={{ taskId: String(task.id) }}
          draggable={false}
          className={`min-w-0 flex-1 cursor-pointer text-sm font-medium wrap-anywhere hover:underline ${task.status === "done" || task.status === "cancelled" ? "text-muted-foreground line-through" : ""}`}
        >
          {task.name}
        </Link>
        <button
          type="button"
          ref={setActivatorNodeRef}
          {...attributes}
          onKeyDown={(event) => listeners?.onKeyDown?.(event)}
          aria-label={`Move ${task.name}`}
          className="hidden shrink-0 cursor-grab text-muted-foreground md:block"
        >
          <GripVertical size={14} aria-hidden="true" />
        </button>
      </div>
      {(task.effective_spaces.length > 0 || task.labels.length > 0) && (
        <div className="flex min-w-0 flex-wrap items-center gap-1.5 pl-5">
          <SpaceChips spaces={task.effective_spaces} />
          <LabelChips labels={task.labels} />
        </div>
      )}
      <div className="flex flex-wrap items-center gap-x-2 gap-y-1 text-xs text-muted-foreground">
        <ItemKey value={task.key} />
        {statuses.length > 1 && (
          <span className="max-md:hidden">
            <StatusSelect
              kind="task"
              status={task.status}
              options={statuses}
              onChange={(status) => changeStatus(status, task.id)}
            />
          </span>
        )}
        {/* No drag on mobile, so every card gets the full status list there. */}
        <span className="md:hidden">
          <StatusSelect
            kind="task"
            status={task.status}
            onChange={(status) => changeStatus(status, task.id)}
          />
        </span>
        <StepSegments statuses={task.step_statuses} />
        <span title="Steps complete">
          {task.progress.done}/{task.progress.total}
        </span>
        <span className="inline-flex items-center gap-0.5" title="Comments">
          <MessageSquare size={12} aria-hidden="true" />{" "}
          <span className="sr-only">Comments: </span>
          {task.comment_count}
        </span>
        <DueChip due={task.deadline} today={today} />
        <span
          className="ml-auto inline-flex items-center gap-0.5 text-primary"
          title="Pinned steps"
        >
          <Pin size={12} aria-hidden="true" />{" "}
          <span className="sr-only">Pinned steps: </span>
          {task.pinned_step_count}
        </span>
      </div>
    </article>
  )
}
