import { useRef, useState } from "react"
import {
  closestCorners,
  DndContext,
  DragOverlay,
  type DragMoveEvent,
  KeyboardSensor,
  MouseSensor,
  pointerWithin,
  useSensor,
  useSensors,
  type DragEndEvent,
} from "@dnd-kit/core"
import { sortableKeyboardCoordinates } from "@dnd-kit/sortable"
import { createFileRoute } from "@tanstack/react-router"
import { Button } from "@workspace/ui/components/button"
import { toast } from "sonner"
import { KindIcon, SpaceFilter } from "@/components"
import { edgeOf, finalIndex, sortableEdge } from "@/components/drag"
import {
  BacklogList,
  goalKey,
  goalOf,
  groupByGoal,
  itemKey,
  listKey,
  sortKey,
  type List,
} from "@/components/backlog/backlog-list"
import { InlineName } from "@/components/backlog/inline-name"
import { RealmField } from "@/components/realms"
import { useBacklog, useCreateBacklogList, useMoveBacklogItem } from "@/lib/api"
import type { BacklogItem } from "@/lib/api-types"

export const Route = createFileRoute("/backlog")({
  validateSearch: (search: Record<string, unknown>): { space?: string; group?: "goal" } => ({
    space: typeof search.space === "string" && search.space.trim() ? search.space.trim() : undefined,
    group: search.group === "goal" ? "goal" : undefined,
  }),
  component: BacklogPage,
})

const same = (a: BacklogItem, b: BacklogItem) => a.key === b.key

/** Maps a drop index among the shown rows to its index in the whole list. */
function fullIndex(
  full: BacklogItem[],
  shown: BacklogItem[],
  moved: BacklogItem,
  index: number,
  withinGroup: boolean
) {
  const rest = full.filter((item) => !same(item, moved))
  const rows = shown.filter((item) => !same(item, moved))
  const before = rows[index]
  if (before) return rest.findIndex((item) => same(item, before))
  const last = withinGroup ? rows.at(-1) : undefined
  return last ? rest.findIndex((item) => same(item, last)) + 1 : rest.length
}

function BacklogPage() {
  const { space, group } = Route.useSearch()
  const navigate = Route.useNavigate()
  const backlog = useBacklog()
  const create = useCreateBacklogList()
  const move = useMoveBacklogItem()
  const moveInFlight = useRef(false)
  const [addingList, setAddingList] = useState(false)
  const [dragging, setDragging] = useState<BacklogItem | null>(null)
  const [dropAt, setDropAt] = useState<string | null>(null)
  const fullLists: List[] = backlog.data
    ? [
        { id: null, name: "Backlog", items: backlog.data.general },
        ...backlog.data.lists,
      ]
    : []
  // The space filter only hides rows: moves map indexes back onto the whole lists.
  const lists = space
    ? fullLists.map((list) => ({
        ...list,
        items: list.items.filter((item) => item.effective_spaces.some((name) => name.toLowerCase() === space.toLowerCase())),
      }))
    : fullLists
  const whole = (list: List) => fullLists.find(({ id }) => id === list.id) ?? list
  const groups = group && new Map(lists.map((list) => [
    list.id, groupByGoal(whole(list).items, list.items),
  ]))
  const sensors = useSensors(
    useSensor(MouseSensor, { activationConstraint: { distance: 5 } }),
    useSensor(KeyboardSensor, { coordinateGetter: sortableKeyboardCoordinates })
  )

  async function moveItem(
    item: BacklogItem,
    from: List,
    to: List,
    index: number,
    groupRows?: BacklogItem[]
  ) {
    if (moveInFlight.current) return
    const { key } = item
    const oldIndex = whole(from).items.findIndex((row) => same(row, item))
    index = fullIndex(whole(to).items, groupRows ?? to.items, item, index, groupRows !== undefined)
    if (oldIndex < 0 || (from.id === to.id && oldIndex === index)) return

    moveInFlight.current = true
    try {
      await move.mutateAsync({ key, list_id: to.id, index })
      toast(`Moved to ${to.name}`, {
        id: `backlog-${key}`,
        action: {
          label: "Undo",
          onClick: async (event) => {
            event.preventDefault()
            if (moveInFlight.current) return
            moveInFlight.current = true
            try {
              await move.mutateAsync({
                key,
                list_id: from.id,
                index: oldIndex,
              })
              toast.dismiss(`backlog-${key}`)
            } catch (error) {
              toast.error(
                error instanceof Error ? error.message : "Could not undo move"
              )
            } finally {
              moveInFlight.current = false
            }
          },
        },
      })
    } catch (error) {
      toast.error(
        error instanceof Error ? error.message : "Could not move item"
      )
    } finally {
      moveInFlight.current = false
    }
  }

  function resolveDrop({ active, activatorEvent, over }: DragMoveEvent) {
    if (!over) return null
    const source = active.data.current?.sortable
    const target = over.data.current?.sortable
    const headingListKey = over.data.current?.backlogListKey
    const from = lists.find(({ id }) => sortKey(id) === source?.containerId)
    const to = target
      ? lists.find(({ id }) => sortKey(id) === target.containerId)
      : lists.find((list) => listKey(list.id) === (headingListKey ?? over.id))
    if (!from || !to || !source) return null
    const item = from.items.find((row) => itemKey(row) === active.id)
    if (!item) return null

    const goalId = groups ? goalOf(item)?.key : undefined
    if (headingListKey && over.id !== goalKey(to.id, goalId)) return null
    const groupRows = groups
      ? groups.get(to.id)?.find(({ goal }) => goal?.key === goalId)?.items ?? []
      : undefined
    const rows = groupRows ?? to.items
    const targetIndex = target ? rows.findIndex((row) => itemKey(row) === over.id) : -1
    if (target && targetIndex < 0) return null

    const sourceIndex = from.id === to.id ? rows.indexOf(item) : -1
    const edge = target
      ? groups && from.id === to.id
        ? sortableEdge(active, over, activatorEvent, source.index, target.index)
        : edgeOf(active, over)
      : headingListKey ? "top" : "bottom"
    const slot = target ? targetIndex + Number(edge === "bottom") : headingListKey ? 0 : rows.length
    const index = finalIndex(sourceIndex, slot)
    if (index === sourceIndex) return null
    const anchor = target ? rows[targetIndex] : headingListKey ? rows[0] : rows.at(-1)
    const at = `${anchor ? itemKey(anchor) : listKey(to.id)}|${edge}`
    return { item, from, to, index, groupRows, at }
  }

  function onDragEnd(event: DragEndEvent) {
    setDragging(null)
    setDropAt(null)
    const drop = resolveDrop(event)
    if (drop) void moveItem(drop.item, drop.from, drop.to, drop.index, drop.groupRows)
  }

  return (
    <div className="space-y-4">
      <header className="flex flex-wrap items-center justify-between gap-2">
        <div>
          <h1>Backlog</h1>
          <p className="text-sm text-muted-foreground">
            Tasks in backlog status, each with its backlog subtasks{space && ` · ${space}`}
          </p>
        </div>
        <div className="flex items-center gap-2">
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
          <Button
            type="button"
            variant="outline"
            aria-pressed={group === "goal"}
            className="aria-pressed:border-primary/40 aria-pressed:text-primary"
            onClick={() =>
              void navigate({
                resetScroll: false,
                viewTransition: false,
                search: (previous) => ({ ...previous, group: group ? undefined : "goal" }),
              })
            }
          >
            Group by goal
          </Button>
        </div>
      </header>
      {backlog.isPending && <p role="status">Loading backlog…</p>}
      {backlog.error && <p role="alert">{backlog.error.message}</p>}
      {backlog.data && (
        <>
          <DndContext
            sensors={sensors}
            onDragStart={({ active }) =>
              setDragging(
                lists
                  .flatMap((list) => list.items)
                  .find((item) => itemKey(item) === active.id) ?? null
              )
            }
            onDragMove={(event) => setDropAt(resolveDrop(event)?.at ?? null)}
            onDragOver={groups ? (event) => setDropAt(resolveDrop(event)?.at ?? null) : undefined}
            onDragCancel={() => {
              setDragging(null)
              setDropAt(null)
            }}
            onDragEnd={onDragEnd}
            collisionDetection={(args) => {
              if (!args.pointerCoordinates) return closestCorners(args)
              const hits = pointerWithin(args)
              const rowOrHeading = hits.find(({ id }) =>
                args.droppableContainers.some(
                  (container) =>
                    container.id === id &&
                    (container.data.current?.sortable || container.data.current?.backlogListKey)
                )
              )
              return rowOrHeading ? [rowOrHeading] : hits
            }}
          >
            {lists.map((list) => (
              <BacklogList
                key={listKey(list.id)}
                list={list}
                lists={lists}
                groups={groups?.get(list.id)}
                moving={move.isPending}
                dropAt={dropAt}
                onMove={moveItem}
              />
            ))}
            <DragOverlay dropAnimation={null}>
              {dragging && (
                <div className="drag-preview">
                  <KindIcon kind={dragging.kind} className="shrink-0" />
                  <span>{dragging.name}</span>
                </div>
              )}
            </DragOverlay>
          </DndContext>
          {addingList ? (
            <InlineName
              label="List name"
              submitLabel="Create list"
              onSave={(name, fields) => create.mutateAsync({ name, realm: String(fields.get("realm")) })}
              onClose={() => setAddingList(false)}
            >
              <RealmField className="w-auto py-1" />
            </InlineName>
          ) : (
            <Button variant="outline" onClick={() => setAddingList(true)}>
              + New list
            </Button>
          )}
        </>
      )}
    </div>
  )
}
