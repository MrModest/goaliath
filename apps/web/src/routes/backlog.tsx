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
import { edgeOf, finalIndex } from "@/components/drag"
import {
  BacklogList,
  itemKey,
  listKey,
  sortKey,
  type List,
} from "@/components/backlog/backlog-list"
import { InlineName } from "@/components/backlog/inline-name"
import { useBacklog, useCreateBacklogList, useMoveBacklogItem } from "@/lib/api"
import type { BacklogItem } from "@/lib/api-types"

export const Route = createFileRoute("/backlog")({
  validateSearch: (search: Record<string, unknown>): { space?: string } => ({
    space: typeof search.space === "string" && search.space.trim() ? search.space.trim() : undefined,
  }),
  component: BacklogPage,
})

const same = (a: BacklogItem, b: BacklogItem) => a.kind === b.kind && a.id === b.id

/** Maps a drop index among the shown rows of a list to its index in the whole list. */
function fullIndex(full: BacklogItem[], shown: BacklogItem[], moved: BacklogItem, index: number) {
  const rest = full.filter((item) => !same(item, moved))
  const before = shown.filter((item) => !same(item, moved))[index]
  return before ? rest.findIndex((item) => same(item, before)) : rest.length
}

function BacklogPage() {
  const { space } = Route.useSearch()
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
  const sensors = useSensors(
    useSensor(MouseSensor, { activationConstraint: { distance: 5 } }),
    useSensor(KeyboardSensor, { coordinateGetter: sortableKeyboardCoordinates })
  )

  async function moveItem(
    item: BacklogItem,
    from: List,
    to: List,
    index: number
  ) {
    if (moveInFlight.current) return
    const { kind, id } = item
    const oldIndex = whole(from).items.findIndex((row) => same(row, item))
    index = fullIndex(whole(to).items, to.items, item, index)
    if (oldIndex < 0 || (from.id === to.id && oldIndex === index)) return

    moveInFlight.current = true
    try {
      await move.mutateAsync({ kind, id, list_id: to.id, index })
      toast(`Moved to ${to.name}`, {
        id: `backlog-${kind}-${id}`,
        action: {
          label: "Undo",
          onClick: async (event) => {
            event.preventDefault()
            if (moveInFlight.current) return
            moveInFlight.current = true
            try {
              await move.mutateAsync({
                kind,
                id,
                list_id: from.id,
                index: oldIndex,
              })
              toast.dismiss(`backlog-${kind}-${id}`)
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

  function resolveDrop({ active, over }: DragMoveEvent) {
    if (!over) return null
    const source = active.data.current?.sortable
    const target = over.data.current?.sortable
    const from = lists.find(({ id }) => sortKey(id) === source?.containerId)
    const to = target
      ? lists.find(({ id }) => sortKey(id) === target.containerId)
      : lists.find((list) => listKey(list.id) === over.id)
    if (!from || !to || !source) return null
    const item = from.items[source.index]
    if (!item || itemKey(item) !== active.id) return null
    const edge = target ? edgeOf(active, over) : "bottom"
    const slot = target ? target.index + Number(edge === "bottom") : to.items.length
    const index = finalIndex(from.id === to.id ? source.index : -1, slot)
    if (from.id === to.id && index === source.index) return null
    const last = to.items.at(-1)
    const anchor = target ? String(over.id) : last ? itemKey(last) : listKey(to.id)
    return { item, from, to, index, at: `${anchor}|${edge}` }
  }

  function onDragEnd(event: DragEndEvent) {
    setDragging(null)
    setDropAt(null)
    const drop = resolveDrop(event)
    if (drop) void moveItem(drop.item, drop.from, drop.to, drop.index)
  }

  return (
    <div className="space-y-4">
      <header className="flex flex-wrap items-center justify-between gap-2">
        <div>
          <h1>Backlog</h1>
          <p className="text-sm text-muted-foreground">
            Open projects and tasks{space && ` · ${space}`}
          </p>
        </div>
        <SpaceFilter
          value={space}
          onChange={(space) =>
            void navigate({ resetScroll: false, viewTransition: false, search: { space } })
          }
        />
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
            onDragCancel={() => {
              setDragging(null)
              setDropAt(null)
            }}
            onDragEnd={onDragEnd}
            collisionDetection={(args) => {
              if (!args.pointerCoordinates) return closestCorners(args)
              const hits = pointerWithin(args)
              const row = hits.find(({ id }) =>
                args.droppableContainers.some(
                  (container) =>
                    container.id === id && container.data.current?.sortable
                )
              )
              return row ? [row] : hits
            }}
          >
            {lists.map((list) => (
              <BacklogList
                key={listKey(list.id)}
                list={list}
                lists={lists}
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
              onSave={(name) => create.mutateAsync({ name })}
              onClose={() => setAddingList(false)}
            />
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
