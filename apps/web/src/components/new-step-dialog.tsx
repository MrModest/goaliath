import { useEffect, useRef, useState } from "react"
import { useDebouncedValue } from "@tanstack/react-pacer"
import { X } from "lucide-react"
import { Button } from "@workspace/ui/components/button"
import { useCreateStep, useSidebar, useTask, useTaskSearch } from "@/lib/api"
import { parseStep } from "@/lib/parse-step"
import type { TaskOption } from "@/lib/api-types"
import { DueChip, EnvChip } from "./chips"
import { KindIcon } from "./kind-icon"

const lastTaskKey = "goaliath:last-step-task"

function readLastTask() {
  try {
    const id = Number(localStorage.getItem(lastTaskKey))
    return Number.isSafeInteger(id) && id > 0 ? id : null
  } catch {
    return null
  }
}

function NewStepForm({ close }: { close: () => void }) {
  const [lastTask] = useState(readLastTask)
  const [selection, setSelection] = useState<TaskOption | null>(null)
  const [text, setText] = useState("")
  const [search, setSearch] = useState("")
  const [query] = useDebouncedValue(search.trim(), { wait: 220 })
  const results = useTaskSearch(query)
  const sidebar = useSidebar()
  const savedTask = useTask(lastTask ?? 0, lastTask !== null && !selection).data
  const task =
    selection ??
    (savedTask &&
    savedTask.status !== "done" &&
    savedTask.status !== "cancelled"
      ? savedTask
      : null)
  const create = useCreateStep(task?.id ?? 0)
  const today = sidebar.data?.today
  const environments = sidebar.data?.environments ?? []
  const step = today ? parseStep(text, environments, today) : null

  return (
    <form
      className="new-step-form"
      aria-busy={create.isPending}
      onSubmit={(event) => {
        event.preventDefault()
        if (!task || !step?.text || create.isPending) return
        create.mutate(step, {
          onSuccess: () => {
            try {
              localStorage.setItem(lastTaskKey, String(task.id))
            } catch {
              // A browser can disable localStorage.
            }
            close()
          },
        })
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
      {step && today && (step.due || step.environment_id != null) && (
        <div className="step-preview">
          <DueChip due={step.due} today={today} />
          <EnvChip
            environment={environments.find(
              (environment) => environment.id === step.environment_id
            )}
            showName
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
        placeholder="Search open tasks…"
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
            <li key={result.id}>
              <button
                type="button"
                aria-pressed={task?.id === result.id}
                disabled={create.isPending}
                onClick={() => setSelection(result)}
              >
                <KindIcon kind="task" />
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
      <div className="dialog-actions">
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
}: {
  open: boolean
  onOpenChange: (open: boolean) => void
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
      {open && <NewStepForm close={() => onOpenChange(false)} />}
    </dialog>
  )
}
