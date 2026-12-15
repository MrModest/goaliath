import { Fragment, useState } from "react"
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
import { Breadcrumb, ItemKey, KindIcon, LabelChips, PinButton, SpaceChips, StatusSelect } from "@/components"
import { OptionSelect } from "@/components/pickers"
import {
  useCreateProject,
  useCreateTask,
  useDeleteBacklogList,
  useUpdateBacklogList,
  useUpdateProject,
  useUpdateTask,
} from "@/lib/api"
import type { BacklogItem, Crumb, Id, TaskStatus } from "@/lib/api-types"
import { DropLine, type Edge } from "@/components/drag"
import { InlineName } from "./inline-name"
import { useListMotion } from "@/lib/motion"

export type List = { id: Id | null; name: string; items: BacklogItem[] }
export type GoalGroup = { goal: Crumb | undefined; items: BacklogItem[] }
export const listKey = (id: List["id"]) => `list-${id ?? "general"}`
export const sortKey = (id: List["id"]) => `sort-${listKey(id)}`
export const itemKey = ({ kind, id }: BacklogItem) => `${kind}-${id}`
export const goalKey = (id: List["id"], goalId: Id | undefined) =>
  `goal-${listKey(id)}-${goalId ?? "none"}`
export const goalOf = (item: BacklogItem) =>
  item.breadcrumb.find(({ kind }) => kind === "goal")

export function groupByGoal(full: BacklogItem[], shown: BacklogItem[]) {
  const groups = new Map<Id | undefined, GoalGroup>()
  const visible = new Set(shown)
  // Filtered rows still determine each goal's first position in the manual order.
  for (const item of full) {
    const goal = goalOf(item)
    const group = groups.get(goal?.id) ?? { goal, items: [] }
    if (visible.has(item)) group.items.push(item)
    groups.set(goal?.id, group)
  }
  return [...groups.values()]
    .filter(({ items }) => items.length > 0)
    .sort((a, b) => Number(!a.goal) - Number(!b.goal))
}

export function BacklogList({
  list,
  lists,
  groups,
  moving,
  dropAt,
  onMove,
}: {
  list: List
  lists: List[]
  groups?: GoalGroup[]
  moving: boolean
  dropAt: string | null
  onMove: (item: BacklogItem, from: List, to: List, index: number) => void
}) {
  const { setNodeRef } = useDroppable({ id: listKey(list.id) })
  const createTask = useCreateTask()
  const createProject = useCreateProject()
  const [adding, setAdding] = useState<"task" | "project" | null>(null)
  const [rows] = useListMotion()
  const destinations = lists.filter(({ id }) => id !== list.id)
  const renderRow = (item: BacklogItem) => (
    <BacklogRow
      key={itemKey(item)}
      item={item}
      destinations={destinations}
      moving={moving}
      dropEdge={dropAt?.startsWith(`${itemKey(item)}|`) && (dropAt.split("|")[1] as Edge)}
      onMove={(target) => onMove(item, list, target, target.items.length)}
    />
  )

  return (
    <section
      ref={setNodeRef}
      className={`min-w-0 rounded-xl border border-border ${dropAt === `${listKey(list.id)}|bottom` ? "drag-source" : ""}`}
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
        items={(groups ? groups.flatMap(({ items }) => items) : list.items).map(itemKey)}
        strategy={verticalListSortingStrategy}
      >
        <ul ref={rows}>
          {groups
            ? groups.map((group) => (
                <Fragment key={goalKey(list.id, group.goal?.id)}>
                  <GoalHeading listId={list.id} group={group} />
                  {group.items.map(renderRow)}
                </Fragment>
              ))
            : list.items.map(renderRow)}
        </ul>
      </SortableContext>
      <div className="border-t border-border px-3 py-1.5">
        {adding ? (
          <InlineName
            label={adding === "task" ? "Task name" : "Project name"}
            submitLabel={`Add ${adding}`}
            onSave={(name) => {
              const body = { name, parent: null, backlog_list_id: list.id }
              return adding === "task"
                ? createTask.mutateAsync(body)
                : createProject.mutateAsync(body)
            }}
            onClose={() => setAdding(null)}
          />
        ) : (
          <>
            <Button
              size="sm"
              variant="ghost"
              className="text-muted-foreground"
              onClick={() => setAdding("task")}
            >
              + Add task
            </Button>
            <Button
              size="sm"
              variant="ghost"
              className="text-muted-foreground"
              onClick={() => setAdding("project")}
            >
              + Add project
            </Button>
          </>
        )}
      </div>
    </section>
  )
}

function GoalHeading({ listId, group: { goal, items } }: { listId: List["id"]; group: GoalGroup }) {
  const { setNodeRef } = useDroppable({
    id: goalKey(listId, goal?.id),
    data: { backlogListKey: listKey(listId) },
  })
  return (
    <li ref={setNodeRef} className="flex items-center gap-2 border-t border-border bg-muted/30 px-3 py-1.5">
      <h3 className="min-w-0 text-sm font-medium wrap-anywhere">
        {goal ? (
          <Link to="/goals/$goalId" params={{ goalId: String(goal.id) }} className="hover:underline">
            {goal.name}
          </Link>
        ) : "No goal"}
      </h3>
      <span className="shrink-0 text-xs text-muted-foreground">
        {items.length} {items.length === 1 ? "item" : "items"}
      </span>
    </li>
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
  dropEdge,
  onMove,
}: {
  item: BacklogItem
  destinations: List[]
  moving: boolean
  dropEdge?: Edge | false
  onMove: (target: List) => void
}) {
  const task = useUpdateTask(item.id)
  const project = useUpdateProject(item.id)
  const {
    setNodeRef,
    setActivatorNodeRef,
    attributes,
    listeners,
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
      className={`relative grid grid-cols-[minmax(0,1fr)_auto_auto] items-center gap-x-2 gap-y-1 border-t border-border bg-background px-3 py-2 text-sm md:grid-cols-[auto_minmax(0,5fr)_minmax(0,4fr)_7rem_2rem] md:gap-x-3 md:py-1 ${isDragging ? "drag-source" : ""}`}
    >
      <DropLine edge={dropEdge} />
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
            disabled={moving}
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
            disabled={moving}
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
      {destinations.length > 0 && (
        <div className="col-span-3 md:hidden">
          <OptionSelect
            label={`Move ${item.name} to a list`}
            heading="Move to"
            size="sm"
            value={null}
            placeholder="Move to…"
            disabled={moving}
            options={destinations.map(({ id, name }) => ({
              value: listKey(id),
              label: name,
            }))}
            onChange={(value) => {
              const target = destinations.find(({ id }) => listKey(id) === value)
              if (target) onMove(target)
            }}
          />
        </div>
      )}
    </li>
  )
}
