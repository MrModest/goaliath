import { useEffect, useLayoutEffect, useRef, useState } from "react"
import { createPortal } from "react-dom"
import {
  DndContext,
  DragOverlay,
  KeyboardSensor,
  MouseSensor,
  closestCenter,
  pointerWithin,
  useDndContext,
  useSensor,
  useSensors,
} from "@dnd-kit/core"
import { createFileRoute } from "@tanstack/react-router"
import { Button } from "@workspace/ui/components/button"
import { Pin } from "lucide-react"
import {
  BoardColumn,
  ColumnCount,
  columnLabels,
  columnStatuses,
} from "@/components/board/board-column"
import { SpaceFilter } from "@/components"
import { BoardGoalPicker } from "@/components/board/board-goal-picker"
import { useBoard, useUpdateTaskStatus } from "@/lib/api"
import type { BoardColumnId } from "@/lib/api-types"
import { reducedMotion } from "@/lib/motion"

const desktopQuery = "(min-width: 48rem)"

function BoardDragPreview() {
  const { active } = useDndContext()
  return createPortal(
    <DragOverlay dropAnimation={null} style={{ pointerEvents: "none" }} zIndex={50}>
      {active && (
        <div
          className="box-border h-full rounded-lg border border-border bg-card px-2.5 py-2.5 text-sm font-medium wrap-anywhere text-card-foreground shadow-lg"
          aria-hidden="true"
        >
          {active.data.current?.name}
        </div>
      )}
    </DragOverlay>,
    document.body
  )
}

/** Goal keys from the `goals` search param, such as "LIFE-1,HMLB-4". Anything that isn't a key is dropped. */
function goalKeys(value: unknown) {
  if (typeof value !== "string") return []
  return [
    ...new Set(
      value
        .split(",")
        .map((key) => key.trim().toUpperCase())
        .filter((key) => /^[A-Z]+-[1-9]\d*$/.test(key))
    ),
  ]
}

const keyNumber = (key: string) => Number(key.split("-")[1])

function goalParam(keys: string[]) {
  return keys.length ? keys.toSorted((a, b) => keyNumber(a) - keyNumber(b)).join(",") : undefined
}

export const Route = createFileRoute("/board")({
  validateSearch: (
    search: Record<string, unknown>
  ): { pinned?: 0 | 1; goals?: string; space?: string; column?: BoardColumnId } => {
    const { pinned, goals, space, column } = search
    return {
      pinned: pinned === 0 || pinned === 1 ? pinned : undefined,
      goals: goalParam(goalKeys(goals)),
      space: typeof space === "string" && space.trim() ? space.trim() : undefined,
      column:
        typeof column === "string" && Object.hasOwn(columnLabels, column)
          ? (column as BoardColumnId)
          : undefined,
    }
  },
  component: BoardPage,
})

function BoardPage() {
  const { pinned, goals, space, column: searchColumn } = Route.useSearch()
  const navigate = Route.useNavigate()
  const pinnedOnly = pinned !== 0
  const selectedGoals = goalKeys(goals)
  const board = useBoard({ pinned: pinnedOnly ? undefined : false, goals, space })
  const [selected, setSelected] = useState(0)
  const [desktop, setDesktop] = useState(() => matchMedia(desktopQuery).matches)
  const scroller = useRef<HTMLDivElement>(null)
  const indicator = useRef<HTMLSpanElement>(null)
  const [landing, setLanding] = useState<{ key: string; to: BoardColumnId }>()
  const move = useUpdateTaskStatus()
  const columns = board.data?.columns ?? []
  const today = board.data?.today
  const restoreIndex = Math.max(
    0,
    columns.findIndex(({ id }) => id === searchColumn)
  )

  useEffect(() => {
    const media = matchMedia(desktopQuery)
    const update = () => setDesktop(media.matches)
    media.addEventListener("change", update)
    return () => media.removeEventListener("change", update)
  }, [])

  useLayoutEffect(() => {
    const track = scroller.current
    const underline = indicator.current
    if (!today || desktop || !track || !underline) return
    const update = () => {
      const progress = track.scrollLeft / track.clientWidth
      underline.style.transform = `translateX(${progress * 100}%)`
      setSelected(Math.round(progress))
    }
    const left = restoreIndex * track.clientWidth
    if (Math.abs(track.scrollLeft - left) > 1) {
      track.scrollTo({ left, behavior: "instant" })
    }
    update()
    track.addEventListener("scroll", update, { passive: true })
    return () => track.removeEventListener("scroll", update)
  }, [desktop, restoreIndex, today])

  function scrollToColumn(index: number) {
    const track = scroller.current
    track?.scrollTo({
      left: index * track.clientWidth,
      behavior: reducedMotion() ? "instant" : "smooth",
    })
  }

  const sensors = useSensors(
    useSensor(MouseSensor, { activationConstraint: { distance: 5 } }),
    useSensor(KeyboardSensor, {
      scrollBehavior: "instant",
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
          <p className="text-sm text-muted-foreground">
            {pinnedOnly ? "Pinned tasks" : "All tasks"}
            {selectedGoals.length > 0 &&
              ` · ${selectedGoals.length} ${selectedGoals.length === 1 ? "goal" : "goals"}`}
            {space && ` · ${space}`}
          </p>
        </div>
        <div className="flex w-full items-center gap-2 md:w-auto md:max-w-full md:flex-wrap">
          <Button
            type="button"
            size="lg"
            variant="outline"
            className="aria-pressed:border-primary/40 aria-pressed:text-primary max-md:w-8"
            aria-label="Pinned only"
            aria-pressed={pinnedOnly}
            onClick={() =>
              void navigate({
                resetScroll: false,
                viewTransition: false,
                search: (previous) => ({
                  ...previous,
                  pinned: pinnedOnly ? 0 : undefined,
                }),
              })
            }
          >
            <Pin
              fill={pinnedOnly ? "currentColor" : "none"}
              aria-hidden="true"
            />
            <span className="hidden md:inline">Pinned only</span>
          </Button>
          <BoardGoalPicker
            keys={selectedGoals}
            onChange={(ids) =>
              void navigate({
                resetScroll: false,
                viewTransition: false,
                search: (previous) => ({ ...previous, goals: goalParam(ids) }),
              })
            }
          />
          <SpaceFilter
            value={space}
            onChange={(space) =>
              void navigate({
                resetScroll: false,
                viewTransition: false,
                search: (previous) => ({ ...previous, space }),
              })
            }
          />
        </div>
      </header>
      {board.isPending && <p role="status">Loading board…</p>}
      {board.error && <p role="alert">{board.error.message}</p>}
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
                aria-selected={selected === index}
                aria-controls={`board-panel-${id}`}
                tabIndex={selected === index ? 0 : -1}
                className="flex min-w-0 items-center justify-center gap-1 px-0.5 py-2 text-xs font-medium whitespace-nowrap text-muted-foreground aria-selected:text-primary"
                onClick={() => scrollToColumn(index)}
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
                    (index + offset + columns.length) % columns.length
                  scrollToColumn(next)
                  document
                    .getElementById(`board-tab-${columns[next].id}`)
                    ?.focus()
                }}
              >
                {columnLabels[id]} <ColumnCount count={task_count} />
              </button>
            ))}
            <span
              aria-hidden="true"
              ref={indicator}
              className="pointer-events-none absolute -bottom-px left-0 h-0.5 w-1/4 bg-primary"
            />
          </div>
          <DndContext
            sensors={sensors}
            collisionDetection={(args) => {
              const pointer = args.pointerCoordinates
              if (!pointer) return closestCenter(args)
              const track = scroller.current
              if (!track) return []
              const { left, top } = track.getBoundingClientRect()
              if (
                pointer.x < left || pointer.x >= left + track.clientWidth ||
                pointer.y < top || pointer.y >= top + track.clientHeight
              ) return []
              return pointerWithin(args)
            }}
            onDragEnd={({ active, over }) => {
              const target = columns.find(({ id }) => id === over?.id)
              if (!target) return
              const taskKey = String(active.id)
              const alreadyInTarget = target.items.some((item) => item.task.key === taskKey)
              if (alreadyInTarget) return
              setLanding({ key: taskKey, to: target.id })
              move.mutate(
                { status: columnStatuses[target.id][0], key: taskKey },
                { onSettled: () => setLanding(undefined) }
              )
            }}
          >
            <div
              ref={scroller}
              className="flex items-start overflow-x-auto overscroll-x-contain max-md:snap-x max-md:snap-mandatory max-md:[scrollbar-width:none] md:grid md:grid-cols-[repeat(4,minmax(12.5rem,1fr))] md:items-stretch md:gap-2 md:overflow-y-hidden md:p-0.5"
              onScrollEnd={({ currentTarget }) => {
                if (desktop || matchMedia(desktopQuery).matches) return
                const index = Math.round(
                  currentTarget.scrollLeft / currentTarget.clientWidth
                )
                const id = columns[index]?.id
                if (id && id !== (searchColumn ?? "todo")) {
                  void navigate({
                    replace: true,
                    resetScroll: false,
                    viewTransition: false,
                    search: (previous) => ({ ...previous, column: id }),
                  })
                }
              }}
            >
              {columns.map((column, index) => (
                <BoardColumn
                  key={column.id}
                  column={column}
                  mobile={!desktop}
                  inactive={!desktop && selected !== index}
                  today={today}
                  changeStatus={(status, key) => move.mutate({ status, key })}
                  hiddenTask={
                    landing && landing.to !== column.id ? landing.key : undefined
                  }
                />
              ))}
            </div>
            <BoardDragPreview />
          </DndContext>
        </>
      )}
    </div>
  )
}
