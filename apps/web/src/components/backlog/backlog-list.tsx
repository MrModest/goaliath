import { useState } from "react"
import { useDroppable } from "@dnd-kit/core"
import {
  SortableContext,
  useSortable,
  verticalListSortingStrategy,
} from "@dnd-kit/sortable"
import { Link } from "@tanstack/react-router"
import { GripVertical, Pencil } from "lucide-react"
import { toast } from "sonner"
import { Button } from "@workspace/ui/components/button"
import { Breadcrumb, KindIcon, PinButton, StatusSelect } from "@/components"
import {
  useCreateTask,
  useDeleteBacklogList,
  useUpdateBacklogList,
  useUpdateProject,
  useUpdateTask,
} from "@/lib/api"
import type { BacklogItem, Id, TaskStatus } from "@/lib/api-types"
import { InlineName } from "./inline-name"

export type List = { id: Id | null; name: string; items: BacklogItem[] }
export const listKey = (id: List["id"]) => `list-${id ?? "general"}`
export const sortKey = (id: List["id"]) => `sort-${listKey(id)}`
const itemKey = ({ kind, id }: BacklogItem) => `${kind}-${id}`

export function BacklogList({
  list,
  lists,
  moving,
  onMove,
}: {
  list: List
  lists: List[]
  moving: boolean
  onMove: (item: BacklogItem, from: List, to: List, index: number) => void
}) {
  const { setNodeRef, isOver } = useDroppable({ id: listKey(list.id) })
  const create = useCreateTask()
  const [addingTask, setAddingTask] = useState(false)

  return (
    <section
      ref={setNodeRef}
      className={`min-w-0 rounded-xl border border-border ${isOver ? "ring-2 ring-primary" : ""}`}
    >
      <header className="flex flex-wrap items-center gap-x-3 gap-y-1 px-3 py-2">
        {list.id === null ? (
          <h2 className="font-semibold">{list.name}</h2>
        ) : (
          <ListTitle id={list.id} name={list.name} />
        )}
        <span className="text-xs text-muted-foreground">
          {list.items.length} {list.items.length === 1 ? "item" : "items"}
        </span>
      </header>
      <SortableContext
        id={sortKey(list.id)}
        items={list.items.map(itemKey)}
        strategy={verticalListSortingStrategy}
      >
        <ul>
          {list.items.map((item) => (
            <BacklogRow
              key={itemKey(item)}
              item={item}
              destinations={lists.filter(({ id }) => id !== list.id)}
              moving={moving}
              onMove={(target) =>
                onMove(item, list, target, target.items.length)
              }
            />
          ))}
        </ul>
      </SortableContext>
      <div className="border-t border-border px-3 py-1.5">
        {addingTask ? (
          <InlineName
            label="Task name"
            submitLabel="Add task"
            onSave={(name) =>
              create.mutateAsync({
                name,
                parent: null,
                backlog_list_id: list.id,
              })
            }
            onClose={() => setAddingTask(false)}
          />
        ) : (
          <Button
            size="sm"
            variant="ghost"
            className="text-muted-foreground"
            onClick={() => setAddingTask(true)}
          >
            + Add task
          </Button>
        )}
      </div>
    </section>
  )
}

function ListTitle({ id, name }: { id: Id; name: string }) {
  const [renaming, setRenaming] = useState(false)
  const update = useUpdateBacklogList(id)
  const remove = useDeleteBacklogList(id)

  return (
    <>
      {renaming ? (
        <InlineName
          label="List name"
          value={name}
          submitLabel="Save"
          onSave={(name) => update.mutateAsync({ name })}
          onClose={() => setRenaming(false)}
        />
      ) : (
        <div className="flex min-w-0 items-center gap-1">
          <h2
            className="font-semibold wrap-anywhere"
            onDoubleClick={() => setRenaming(true)}
          >
            {name}
          </h2>
          <Button
            size="icon-sm"
            variant="ghost"
            aria-label={`Rename ${name}`}
            disabled={remove.isPending}
            onClick={() => setRenaming(true)}
          >
            <Pencil size={13} aria-hidden="true" />
          </Button>
        </div>
      )}
      <Button
        size="sm"
        variant="ghost"
        className="order-last ml-auto text-muted-foreground"
        disabled={remove.isPending || renaming}
        onClick={() => {
          if (
            window.confirm(`Delete “${name}”? Its items will move to Backlog.`)
          ) {
            remove.mutate(undefined, {
              onError: (error) => toast.error(error.message),
            })
          }
        }}
      >
        Delete list
      </Button>
    </>
  )
}

function BacklogRow({
  item,
  destinations,
  moving,
  onMove,
}: {
  item: BacklogItem
  destinations: List[]
  moving: boolean
  onMove: (target: List) => void
}) {
  const task = useUpdateTask(item.id)
  const project = useUpdateProject(item.id)
  const {
    setNodeRef,
    setActivatorNodeRef,
    attributes,
    listeners,
    transform,
    transition,
    isDragging,
  } = useSortable({
    id: itemKey(item),
    disabled: moving,
    data: { name: item.name },
  })
  const params = String(item.id)

  return (
    <li
      ref={setNodeRef}
      style={{
        transform: transform
          ? `translate3d(${transform.x}px, ${transform.y}px, 0)`
          : undefined,
        transition,
      }}
      className={`relative grid grid-cols-[minmax(0,1fr)_auto_auto] items-center gap-x-2 gap-y-1 border-t border-border bg-background px-3 py-2 text-sm md:grid-cols-[auto_minmax(0,5fr)_minmax(0,4fr)_7rem_2rem] md:gap-x-3 md:py-1 ${isDragging ? "z-10 shadow-md ring-1 ring-primary" : ""}`}
    >
      <button
        type="button"
        ref={setActivatorNodeRef}
        {...attributes}
        {...listeners}
        aria-label={`Move ${item.name}`}
        className="hidden size-6 cursor-grab items-center justify-center rounded text-muted-foreground active:cursor-grabbing md:inline-flex"
      >
        <GripVertical size={13} aria-hidden="true" />
      </button>
      <div className="flex min-w-0 items-center gap-2">
        <KindIcon kind={item.kind} className="shrink-0" />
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
            disabled={task.isPending || moving}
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
            disabled={project.isPending || moving}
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
            disabled={task.isPending}
            onChange={(pinned) =>
              task.mutate(
                { pinned },
                { onError: (error) => toast.error(error.message) }
              )
            }
          />
        </div>
      )}
      {destinations.length > 0 && (
        <select
          aria-label={`Move ${item.name} to a list`}
          className="col-span-3 w-fit max-w-full rounded-md border border-border bg-card px-2 py-1 text-xs md:hidden"
          value=""
          disabled={moving}
          onChange={(event) => {
            const target = destinations.find(
              ({ id }) => listKey(id) === event.target.value
            )
            if (target) onMove(target)
          }}
        >
          <option value="" disabled>
            Move to…
          </option>
          {destinations.map(({ id, name }) => (
            <option key={listKey(id)} value={listKey(id)}>
              {name}
            </option>
          ))}
        </select>
      )}
    </li>
  )
}
