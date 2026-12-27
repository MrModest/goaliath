import { useEffect, useRef, useState } from "react"
import { useLocation } from "@tanstack/react-router"
import {
  closestCenter,
  DndContext,
  DragOverlay,
  type DragMoveEvent,
  KeyboardSensor,
  PointerSensor,
  useSensor,
  useSensors,
} from "@dnd-kit/core"
import {
  arrayMove,
  SortableContext,
  sortableKeyboardCoordinates,
  useSortable,
  verticalListSortingStrategy,
} from "@dnd-kit/sortable"
import { GripVertical, Plus, Trash2 } from "lucide-react"
import { DatePicker, EnvMultiSelect, PinButton, StepCircle } from "@/components"
import { StepPreview } from "@/components/chips"
import { DropLine, finalIndex, sortableEdge, type Edge } from "@/components/drag"
import {
  useCreateStep,
  useDeleteStep,
  useReorderSteps,
  useUpdateStep,
} from "@/lib/api"
import type { DateStr, Environment, Step, TaskDetail } from "@/lib/api-types"
import { parseStep } from "@/lib/parse-step"
import { useListMotion } from "@/lib/motion"

export function StepChecklist({
  task,
  environments,
  today,
}: {
  task: TaskDetail
  environments: Environment[]
  today: DateStr
}) {
  const create = useCreateStep(task.key)
  const reorder = useReorderSteps(task.key)
  const [entry, setEntry] = useState("")
  const [entryError, setEntryError] = useState("")
  const ids = task.steps.map(({ id }) => id)
  const sensors = useSensors(
    useSensor(PointerSensor, { activationConstraint: { distance: 5 } }),
    useSensor(KeyboardSensor, { coordinateGetter: sortableKeyboardCoordinates })
  )
  const structureBusy = create.isPending || reorder.isPending
  const parsed = parseStep(entry, environments, today)
  const [dragging, setDragging] = useState<Step | null>(null)
  const [drop, setDrop] = useState<{ id: string; edge: Edge } | null>(null)
  const [list] = useListMotion()

  function resolveDrop({ active, over, activatorEvent }: DragMoveEvent) {
    if (!over) return null
    const from = ids.indexOf(String(active.id))
    const target = ids.indexOf(String(over.id))
    const edge = sortableEdge(active, over, activatorEvent, from, target)
    const to = finalIndex(from, target + Number(edge === "bottom"))
    return from < 0 || to === from ? null : { id: String(over.id), edge, from, to }
  }

  function updateDrop(event: DragMoveEvent) {
    setDrop((current) => {
      const next = resolveDrop(event)
      return current?.id === next?.id && current?.edge === next?.edge
        ? current
        : next && { id: next.id, edge: next.edge }
    })
  }

  return (
    <section aria-labelledby="task-steps">
      <h2
        className="mb-2 flex flex-wrap items-baseline gap-2 font-semibold"
        id="task-steps"
      >
        Steps
        <span className="text-sm font-normal text-muted-foreground">
          {task.progress.done} done · {task.progress.total - task.progress.done}{" "}
          to do
        </span>
      </h2>
      <DndContext
        sensors={sensors}
        collisionDetection={closestCenter}
        onDragStart={({ active }) =>
          setDragging(task.steps.find(({ id }) => id === active.id) ?? null)
        }
        onDragMove={updateDrop}
        onDragOver={updateDrop}
        onDragCancel={() => {
          setDragging(null)
          setDrop(null)
        }}
        onDragEnd={(event) => {
          setDragging(null)
          setDrop(null)
          const next = resolveDrop(event)
          if (next && !structureBusy)
            reorder.mutate({ step_ids: arrayMove(ids, next.from, next.to) })
        }}
      >
        <SortableContext items={ids} strategy={verticalListSortingStrategy}>
          <div className="step-checklist-scroll detail-table-scroll md:overflow-x-auto md:overscroll-x-contain">
            <ul ref={list} className="step-checklist-table divide-y divide-border border-y border-border md:w-[max(100%,560px)] md:min-w-min">
              {task.steps.map((step) => (
                <StepRow
                  key={step.id}
                  step={step}
                  environments={environments}
                  today={today}
                  structureBusy={structureBusy}
                  dropEdge={drop?.id === step.id && drop.edge}
                />
              ))}
            </ul>
          </div>
        </SortableContext>
        <DragOverlay dropAnimation={null}>
          {dragging && (
            <div className="drag-preview">
              <span>{dragging.text}</span>
            </div>
          )}
        </DragOverlay>
      </DndContext>
      {reorder.error && (
        <p className="field-error" role="alert">
          {reorder.error.message}
        </p>
      )}
      <form
        className="mt-2 flex items-center gap-2"
        onSubmit={(event) => {
          event.preventDefault()
          if (structureBusy || !entry.trim()) return
          if (!parsed.text) {
            setEntryError("Enter step text along with any date or environment.")
            return
          }
          setEntryError("")
          create.mutate(parsed, {
            onSuccess: () =>
              setEntry((current) => (current === entry ? "" : current)),
          })
        }}
      >
        <Plus
          size={16}
          className="shrink-0 text-muted-foreground"
          aria-hidden="true"
        />
        <input
          className="field-control"
          aria-label="Add a step"
          autoComplete="off"
          enterKeyHint="go"
          placeholder={"Add a step. Try “call Lena tomorrow @phone”"}
          value={entry}
          onChange={(event) => {
            setEntry(event.currentTarget.value)
            setEntryError("")
            if (create.isError) create.reset()
          }}
        />
      </form>
      <div className="ml-6">
        <StepPreview step={parsed} today={today} environments={environments} />
      </div>
      {(entryError || create.error) && (
        <p className="field-error" role="alert">
          {entryError || create.error?.message}
        </p>
      )}
    </section>
  )
}

function StepRow({
  step,
  environments,
  today,
  structureBusy,
  dropEdge,
}: {
  step: Step
  environments: Environment[]
  today: DateStr
  structureBusy: boolean
  dropEdge?: Edge | false
}) {
  const update = useUpdateStep(step.id)
  const hash = useLocation({ select: (location) => location.hash })
  const row = useRef<HTMLLIElement>(null)
  useEffect(() => {
    if (hash === `step-${step.id}`) row.current?.scrollIntoView({ block: "nearest" })
  }, [hash, step.id])
  const remove = useDeleteStep(step.id)
  const [draft, setDraft] = useState<string | null>(null)
  const complete = step.status === "done" || step.status === "skip"
  const busy = remove.isPending
  const { attributes, listeners, setNodeRef, setActivatorNodeRef, isDragging } =
    useSortable({ id: step.id, disabled: busy || structureBusy })

  function deleteStep() {
    if (!busy && !structureBusy && window.confirm(`Delete “${step.text}”?`)) {
      remove.mutate()
    }
  }

  return (
    <li
      id={`step-${step.id}`}
      ref={(element) => { row.current = element; setNodeRef(element) }}
      className={`group relative grid grid-cols-[auto_auto_minmax(0,1fr)_auto] items-center gap-x-2 px-1 py-1.5 transition-colors duration-100 hover:bg-muted/30 md:grid-cols-[auto_auto_minmax(288px,1fr)_max-content] ${isDragging ? "drag-source" : ""} ${hash === `step-${step.id}` ? "step-highlight" : ""}`}
    >
      <DropLine edge={dropEdge} />
      <button
        type="button"
        ref={setActivatorNodeRef}
        {...attributes}
        {...listeners}
        aria-label={`Reorder ${step.text}`}
        className="cursor-grab touch-none rounded px-0.5 text-muted-foreground active:cursor-grabbing"
      >
        <GripVertical size={15} aria-hidden="true" />
      </button>
      <StepCircle
        status={step.status}
        disabled={busy}
        onChange={(status) => update.mutate({ status })}
      />
      {draft === null ? (
        <button
          type="button"
          className={`min-w-0 cursor-text py-1 text-left text-sm line-through transition-[color,text-decoration-color] duration-150 ease-out max-md:col-span-2 ${complete ? "text-muted-foreground" : "decoration-transparent"}`}
          onClick={() => {
            update.reset()
            setDraft(step.text)
          }}
          disabled={busy}
        >
          <span className="step-text line-clamp-2 [overflow-wrap:anywhere]">{step.text}</span>
        </button>
      ) : (
        <input
          aria-label="Step text"
          className="field-control max-md:col-span-2"
          autoFocus
          value={draft}
          onChange={(event) => setDraft(event.currentTarget.value)}
          onBlur={(event) => {
            const text = event.currentTarget.value.trim()
            setDraft(null)
            if (!text) deleteStep()
            else if (text !== step.text)
              update.mutate({ text }, { onError: () => setDraft(text) })
          }}
          onKeyDown={(event) => {
            if (event.nativeEvent.isComposing) return
            if (event.key === "Enter") event.currentTarget.blur()
            if (event.key === "Escape") setDraft(null)
          }}
        />
      )}
      <div className="col-span-2 col-start-3 flex min-w-0 items-center gap-1 whitespace-nowrap max-md:flex-wrap max-md:[&>.picker-chip]:max-w-full max-md:[&>.picker-chip]:overflow-hidden md:col-span-1 md:col-start-4">
        <EnvMultiSelect
          variant="chip"
          value={step.environment_ids}
          environments={environments}
          onChange={(environment_ids) => update.mutate({ environment_ids })}
        />
        <DatePicker
          variant="chip"
          label="Step due date"
          value={step.due}
          today={today}
          onChange={(due) => update.mutate({ due })}
        />
        <span
          className={
            step.pinned
              ? undefined
              : "group-focus-within:opacity-100 group-hover:opacity-100 [@media(hover:hover)]:opacity-0"
          }
        >
          <PinButton
            pinned={step.pinned}
            disabled={busy}
            onChange={(pinned) => update.mutate({ pinned })}
          />
        </span>
        <button
          type="button"
          aria-label="Delete step"
          title="Delete step"
          className="grid size-7 cursor-pointer place-items-center rounded text-muted-foreground hover:text-destructive"
          disabled={busy || structureBusy}
          onClick={deleteStep}
        >
          <Trash2 size={14} aria-hidden="true" />
        </button>
      </div>
      {(update.error || remove.error) && (
        <p className="field-error col-span-2 col-start-3 [overflow-wrap:anywhere]" role="alert">
          {(update.error ?? remove.error)?.message}
        </p>
      )}
    </li>
  )
}
