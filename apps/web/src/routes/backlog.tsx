import { useRef, useState } from "react"
import {
  closestCorners,
  DndContext,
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
import { toast, Toaster } from "sonner"
import {
  BacklogList,
  listKey,
  sortKey,
  type List,
} from "@/components/backlog/backlog-list"
import { InlineName } from "@/components/backlog/inline-name"
import { useTheme } from "@/components/theme-provider"
import { useBacklog, useCreateBacklogList, useMoveBacklogItem } from "@/lib/api"
import type { BacklogItem } from "@/lib/api-types"

export const Route = createFileRoute("/backlog")({ component: BacklogPage })

function BacklogPage() {
  const backlog = useBacklog()
  const create = useCreateBacklogList()
  const move = useMoveBacklogItem()
  const moveInFlight = useRef(false)
  const [addingList, setAddingList] = useState(false)
  const { theme } = useTheme()
  const lists: List[] = backlog.data
    ? [
        { id: null, name: "Backlog", items: backlog.data.general },
        ...backlog.data.lists,
      ]
    : []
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
    const oldIndex = from.items.findIndex(
      (row) => row.kind === kind && row.id === id
    )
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

  function onDragEnd({ active, over }: DragEndEvent) {
    if (!over || active.id === over.id) return
    const source = active.data.current?.sortable
    const target = over.data.current?.sortable
    const from = lists.find(({ id }) => sortKey(id) === source?.containerId)
    const to = target
      ? lists.find(({ id }) => sortKey(id) === target.containerId)
      : lists.find((list) => listKey(list.id) === over.id)
    if (!from || !to || !source) return
    const item = from.items[source.index]
    if (!item || `${item.kind}-${item.id}` !== active.id) return
    const rect = active.rect.current.translated
    const below =
      rect && rect.top + rect.height / 2 > over.rect.top + over.rect.height / 2
    const index = target
      ? target.index + Number(from.id !== to.id && !!below)
      : to.items.length - Number(from.id === to.id)
    void moveItem(item, from, to, index)
  }

  return (
    <div className="space-y-4">
      <header>
        <h1>Backlog</h1>
        <p className="text-sm text-muted-foreground">Open projects and tasks</p>
      </header>
      {backlog.isPending && <p role="status">Loading backlog…</p>}
      {backlog.error && <p role="alert">{backlog.error.message}</p>}
      {backlog.data && (
        <>
          <DndContext
            sensors={sensors}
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
                onMove={moveItem}
              />
            ))}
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
      <Toaster
        theme={theme}
        position="bottom-center"
        mobileOffset={{ bottom: 76 }}
      />
    </div>
  )
}
