import { useState } from "react"
import {
  closestCenter,
  DndContext,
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
import {
  useCreateStep,
  useDeleteStep,
  useReorderSteps,
  useUpdateStep,
} from "@/lib/api"
import type { DateStr, Environment, Step, TaskDetail } from "@/lib/api-types"
import { parseStep } from "@/lib/parse-step"

export function StepChecklist({
  task,
  environments,
  today,
}: {
  task: TaskDetail
  environments: Environment[]
  today: DateStr
}) {
  const create = useCreateStep(task.id)
  const reorder = useReorderSteps(task.id)
  const [entry, setEntry] = useState("")
  const [entryError, setEntryError] = useState("")
  const ids = task.steps.map(({ id }) => id)
  const sensors = useSensors(
    useSensor(PointerSensor, { activationConstraint: { distance: 5 } }),
    useSensor(KeyboardSensor, { coordinateGetter: sortableKeyboardCoordinates })
  )
  const structureBusy = create.isPending || reorder.isPending
  const parsed = parseStep(entry, environments, today)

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
        onDragEnd={({ active, over }) => {
          if (!over || active.id === over.id || structureBusy) return
          const from = ids.indexOf(Number(active.id))
          const to = ids.indexOf(Number(over.id))
          if (from >= 0 && to >= 0)
            reorder.mutate({ step_ids: arrayMove(ids, from, to) })
        }}
      >
        <SortableContext items={ids} strategy={verticalListSortingStrategy}>
          <ul className="divide-y divide-border border-y border-border">
            {task.steps.map((step) => (
              <StepRow
                key={step.id}
                step={step}
                environments={environments}
                today={today}
                structureBusy={structureBusy}
              />
            ))}
          </ul>
        </SortableContext>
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
}: {
  step: Step
  environments: Environment[]
  today: DateStr
  structureBusy: boolean
}) {
  const update = useUpdateStep(step.id)
  const remove = useDeleteStep(step.id)
  const [draft, setDraft] = useState<string | null>(null)
  const complete = step.status === "done" || step.status === "skip"
  const busy = remove.isPending
  const sortable = useSortable({ id: step.id, disabled: busy || structureBusy })
  const transform = sortable.transform
    ? `translate3d(${sortable.transform.x}px, ${sortable.transform.y}px, 0)`
    : undefined

  function deleteStep() {
    if (!busy && !structureBusy && window.confirm(`Delete “${step.text}”?`)) {
      remove.mutate()
    }
  }

  return (
    <li
      ref={sortable.setNodeRef}
      className="group relative grid grid-cols-[auto_auto_minmax(0,1fr)_auto] items-center gap-x-2 py-1.5 hover:bg-muted/30"
      style={{
        transform,
        transition: sortable.transition,
        zIndex: sortable.isDragging ? 1 : undefined,
      }}
    >
      <button
        type="button"
        ref={sortable.setActivatorNodeRef}
        {...sortable.attributes}
        {...sortable.listeners}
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
          className={`min-w-0 cursor-text py-1 text-left text-sm [overflow-wrap:anywhere] max-lg:col-span-2 ${complete ? "text-muted-foreground line-through" : ""}`}
          onClick={() => {
            update.reset()
            setDraft(step.text)
          }}
          disabled={busy}
        >
          {step.text}
        </button>
      ) : (
        <input
          aria-label="Step text"
          className="field-control max-lg:col-span-2"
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
      <div className="col-span-2 col-start-3 flex items-center gap-1 lg:col-span-1 lg:col-start-4">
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
        <p className="field-error col-span-2 col-start-3" role="alert">
          {(update.error ?? remove.error)?.message}
        </p>
      )}
    </li>
  )
}
