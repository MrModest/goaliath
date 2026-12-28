import { useEffect, useRef, useState } from "react"
import { useDebouncedValue } from "@tanstack/react-pacer"
import { X } from "lucide-react"
import { Button } from "@workspace/ui/components/button"
import { Checkbox } from "@workspace/ui/components/checkbox"
import { PortalContainer } from "@workspace/ui/components/popover"
import { useCreateStep, useSidebar, useTask, useTaskSearch } from "@/lib/api"
import { parseStep } from "@/lib/parse-step"
import type { DateStr, ItemKey as Key, TaskOption, Uuid } from "@/lib/api-types"
import { ItemKey } from "./item-key"
import { KindIcon } from "./kind-icon"
import { DatePicker, EnvMultiSelect } from "./pickers"

const lastTaskKey = "goaliath:last-step-task"
const pinKey = "goaliath:pin-new-step"

function readLastTask() {
  try {
    // A key such as LIFE-3; an old numeric id from before keys is ignored.
    const key = localStorage.getItem(lastTaskKey)
    return key && /^[A-Z]+-[1-9]\d*$/.test(key) ? key : null
  } catch {
    return null
  }
}

function NewStepForm({
  close,
  taskKey,
}: {
  close: () => void
  taskKey?: Key
}) {
  const [currentTask] = useState(taskKey)
  const [lastTask] = useState(() => currentTask ?? readLastTask())
  const [pinned, setPinned] = useState(() => {
    try {
      return localStorage.getItem(pinKey) === "true"
    } catch {
      return false
    }
  })
  const [selection, setSelection] = useState<TaskOption | null>(null)
  const [text, setText] = useState("")
  // Picker choices override what the text parser found, once touched.
  const [envOverride, setEnvOverride] = useState<Uuid[] | null>(null)
  const [dueOverride, setDueOverride] = useState<{ due: DateStr | null } | null>(null)
  const [search, setSearch] = useState("")
  const [query] = useDebouncedValue(search.trim(), { wait: 220 })
  const results = useTaskSearch(query)
  const sidebar = useSidebar()
  const saved = useTask(lastTask ?? "", lastTask !== null && !selection).data
  const savedTask = saved?.kind === "task" ? saved : undefined
  const task =
    selection ??
    (savedTask &&
    (currentTask !== undefined ||
      (savedTask.status !== "done" && savedTask.status !== "cancelled"))
      ? savedTask
      : null)
  const create = useCreateStep(task?.key ?? "")
  const today = sidebar.data?.today
  const environments = sidebar.data?.environments ?? []
  const parsed = today ? parseStep(text, environments, today) : null
  const step = parsed && {
    ...parsed,
    environment_ids: envOverride ?? parsed.environment_ids,
    due: dueOverride ? dueOverride.due : parsed.due,
  }

  return (
    <form
      className="new-step-form"
      aria-busy={create.isPending}
      onSubmit={(event) => {
        event.preventDefault()
        if (!task || !step?.text || create.isPending) return
        create.mutate(
          { ...step, pinned },
          {
            onSuccess: () => {
              try {
                localStorage.setItem(lastTaskKey, task.key)
              } catch {
                // A browser can disable localStorage.
              }
              close()
            },
          }
        )
      }}
    >
      <div className="dialog-heading">
        <h2 id="new-step-title">New step</h2>
        <Button
          type="button"
          size="icon-sm"
          variant="ghost"
          aria-label="Close"
          disabled={create.isPending}
          onClick={close}
        >
          <X size={16} />
        </Button>
      </div>
      <label htmlFor="step-text">Step</label>
      <input
        id="step-text"
        className="field-control"
        autoComplete="off"
        required
        placeholder="Call Lena tomorrow @phone"
        value={text}
        readOnly={create.isPending}
        onChange={(event) => setText(event.target.value)}
      />
      {step && today && (
        <div className="flex flex-wrap items-center gap-2">
          <DatePicker
            label="Due date"
            placeholder="No due date"
            value={step.due}
            today={today}
            onChange={(due) => setDueOverride({ due })}
          />
          <EnvMultiSelect
            value={step.environment_ids}
            environments={environments}
            onChange={setEnvOverride}
          />
        </div>
      )}
      <label htmlFor="step-task-search">
        Task{task ? <span className="muted"> · {task.name}</span> : ""}
      </label>
      <input
        id="step-task-search"
        className="field-control"
        type="search"
        autoComplete="off"
        placeholder="Search open tasks or a key like LIFE-3…"
        value={search}
        readOnly={create.isPending}
        onChange={(event) => setSearch(event.target.value)}
        onKeyDown={(event) => {
          if (event.key === "Enter" && !event.nativeEvent.isComposing)
            event.preventDefault()
        }}
      />
      <ul className="step-task-results" aria-label="Open tasks">
        {query === search.trim() &&
          results.data?.map((result) => (
            <li key={result.key}>
              <button
                type="button"
                aria-pressed={task?.key === result.key}
                disabled={create.isPending}
                onClick={() => setSelection(result)}
              >
                <KindIcon kind="task" />
                <ItemKey value={result.key} />
                <span>
                  {result.name}
                  {!!result.breadcrumb.length && (
                    <small>
                      {result.breadcrumb.map((crumb) => crumb.name).join(" › ")}
                    </small>
                  )}
                </span>
              </button>
            </li>
          ))}
        {(query !== search.trim() || results.isPending) && (
          <li className="muted" role="status">
            Searching…
          </li>
        )}
        {query === search.trim() && results.data?.length === 0 && (
          <li className="muted">No matching tasks</li>
        )}
      </ul>
      {(create.error || results.error || sidebar.error) && (
        <p className="field-error" role="alert">
          {(create.error ?? results.error ?? sidebar.error)?.message}
        </p>
      )}
      <label className="flex items-center gap-2 font-normal!">
        <Checkbox
          checked={pinned}
          disabled={create.isPending}
          onCheckedChange={(checked) => {
            setPinned(checked)
            try {
              localStorage.setItem(pinKey, String(checked))
            } catch {
              // A browser can disable localStorage.
            }
          }}
        />
        Pin to Focus
      </label>
      <div className="dialog-actions dialog-footer">
        <Button
          type="button"
          variant="outline"
          disabled={create.isPending}
          onClick={close}
        >
          Cancel
        </Button>
        <Button
          type="submit"
          disabled={!task || !step?.text || create.isPending}
        >
          {create.isPending ? "Adding…" : "Add step"}
        </Button>
      </div>
    </form>
  )
}

export function NewStepDialog({
  open,
  onOpenChange,
  taskKey,
}: {
  open: boolean
  onOpenChange: (open: boolean) => void
  taskKey?: Key
}) {
  const dialog = useRef<HTMLDialogElement>(null)
  useEffect(() => {
    const element = dialog.current
    if (open && element && !element.open) {
      element.showModal()
      element.querySelector<HTMLInputElement>("#step-text")?.focus()
    }
    if (!open && element?.open) element.close()
  }, [open])

  return (
    <dialog
      ref={dialog}
      className="new-step-dialog"
      aria-labelledby="new-step-title"
      onCancel={(event) => {
        event.preventDefault()
        if (!event.currentTarget.querySelector('form[aria-busy="true"]'))
          onOpenChange(false)
      }}
    >
      <PortalContainer.Provider value={dialog}>
        {open && (
          <NewStepForm close={() => onOpenChange(false)} taskKey={taskKey} />
        )}
      </PortalContainer.Provider>
    </dialog>
  )
}
