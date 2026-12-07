import { useState } from "react"
import {
  DndContext,
  KeyboardSensor,
  MouseSensor,
  closestCenter,
  pointerWithin,
  useSensor,
  useSensors,
} from "@dnd-kit/core"
import { createFileRoute } from "@tanstack/react-router"
import {
  BoardColumn,
  columnLabels,
  columnStatuses,
} from "@/components/board/board-column"
import { KindIcon } from "@/components"
import { OptionSelect } from "@/components/pickers"
import { useBoard, useGoals, useUpdateTaskStatus } from "@/lib/api"
import type { BoardColumnId } from "@/lib/api-types"

export const Route = createFileRoute("/board")({
  validateSearch: (search: Record<string, unknown>): { goal?: number } => {
    const { goal } = search
    return typeof goal === "number" && Number.isSafeInteger(goal) && goal > 0
      ? { goal }
      : {}
  },
  component: BoardPage,
})

function BoardPage() {
  const { goal } = Route.useSearch()
  const navigate = Route.useNavigate()
  const board = useBoard({ goal })
  const goals = useGoals()
  const goalOptions = goals.data?.groups.flatMap((group) => group.goals) ?? []
  const [selected, setSelected] = useState<BoardColumnId>("todo")
  const [landing, setLanding] = useState<{ id: number; to: BoardColumnId }>()
  const move = useUpdateTaskStatus()
  const columns = board.data?.columns ?? []
  const today = board.data?.today
  const sensors = useSensors(
    useSensor(MouseSensor, { activationConstraint: { distance: 5 } }),
    useSensor(KeyboardSensor, {
      coordinateGetter: (event, { context, currentCoordinates }) => {
        const offset =
          event.code === "ArrowRight" ? 1 : event.code === "ArrowLeft" ? -1 : 0
        if (!offset) return
        event.preventDefault()
        const current = columns.findIndex(({ id }) => id === context.over?.id)
        const target = columns[current + offset]
        if (current < 0 || !target || !context.collisionRect) return
        const rect = context.droppableRects.get(target.id)
        if (!rect) return
        return {
          x: rect.left + (rect.width - context.collisionRect.width) / 2,
          y: currentCoordinates.y,
        }
      },
    })
  )

  return (
    <div className="space-y-4">
      <header className="flex flex-wrap items-center justify-between gap-2">
        <div>
          <h1>Board</h1>
          <p className="text-sm text-muted-foreground">Pinned tasks</p>
        </div>
        <OptionSelect
          label="Filter by goal"
          heading="Goal"
          className="w-52"
          value={goal === undefined ? "" : String(goal)}
          onChange={(value) =>
            void navigate({ search: value ? { goal: Number(value) } : {} })
          }
          options={[
            { value: "", label: "Any goal" },
            ...goalOptions.map(({ id, name }) => ({
              value: String(id),
              label: name,
              icon: <KindIcon kind="goal" size={14} />,
            })),
          ]}
          placeholder={goal === undefined ? "Any goal" : `Goal ${goal}`}
        />
      </header>
      {board.isPending && <p role="status">Loading board…</p>}
      {board.error && <p role="alert">{board.error.message}</p>}
      {goals.error && (
        <p role="alert">Could not load goal filters. {goals.error.message}</p>
      )}
      {move.error && <p role="alert">{move.error.message}</p>}
      {today && (
        <>
          <div
            className="relative grid grid-cols-4 border-b border-border md:hidden"
            role="tablist"
            aria-label="Task status"
          >
            {columns.map(({ id, task_count }, index) => (
              <button
                type="button"
                role="tab"
                key={id}
                id={`board-tab-${id}`}
                aria-selected={selected === id}
                aria-controls={`board-panel-${id}`}
                tabIndex={selected === id ? 0 : -1}
                className="flex min-w-0 flex-col items-center justify-center gap-0.5 px-0.5 py-2 text-center text-xs font-medium text-muted-foreground aria-selected:text-primary"
                onClick={() => setSelected(id)}
                onKeyDown={(event) => {
                  const offset =
                    event.key === "ArrowRight"
                      ? 1
                      : event.key === "ArrowLeft"
                        ? -1
                        : 0
                  if (!offset) return
                  event.preventDefault()
                  const next =
                    columns[(index + offset + columns.length) % columns.length]
                      .id
                  setSelected(next)
                  document.getElementById(`board-tab-${next}`)?.focus()
                }}
              >
                {columnLabels[id]}{" "}
                <span className="text-muted-foreground">{task_count}</span>
              </button>
            ))}
            <span
              aria-hidden="true"
              className="absolute -bottom-px left-0 h-0.5 w-1/4 bg-primary transition-transform duration-200 ease-out"
              style={{
                transform: `translateX(${Math.max(0, columns.findIndex(({ id }) => id === selected)) * 100}%)`,
              }}
            />
          </div>
          <DndContext
            sensors={sensors}
            collisionDetection={(args) =>
              args.pointerCoordinates
                ? pointerWithin(args)
                : closestCenter(args)
            }
            onDragEnd={({ active, over }) => {
              const target = columns.find(({ id }) => id === over?.id)
              if (!target) return
              const taskId = Number(active.id)
              const alreadyInTarget = target.items.some((item) =>
                item.kind === "task"
                  ? item.task.id === taskId
                  : item.tasks.some(({ id }) => id === taskId)
              )
              if (alreadyInTarget) return
              setLanding({ id: taskId, to: target.id })
              move.mutate(
                { status: columnStatuses[target.id][0], id: taskId },
                { onSettled: () => setLanding(undefined) }
              )
            }}
          >
            <div className="md:grid md:grid-cols-4 md:items-stretch md:gap-2">
              {columns.map((column) => (
                <BoardColumn
                  key={column.id}
                  column={column}
                  selected={selected === column.id}
                  today={today}
                  changeStatus={(status, taskId) =>
                    move.mutate({ status, id: taskId })
                  }
                  hiddenTask={
                    landing && landing.to !== column.id ? landing.id : undefined
                  }
                />
              ))}
            </div>
          </DndContext>
        </>
      )}
    </div>
  )
}
