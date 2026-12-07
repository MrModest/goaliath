import { useRef, useState } from "react"
import { Button } from "@workspace/ui/components/button"
import { PortalContainer } from "@workspace/ui/components/popover"
import { ParentPicker, type ParentChoice } from "@/components/parent-picker"
import { useCreateRoutine } from "@/lib/api"
import { allWeekdays, WeekdayToggles } from "./weekday-toggles"

export function NewRoutineDialog() {
  const dialog = useRef<HTMLDialogElement>(null)
  const [name, setName] = useState("")
  const [parent, setParent] = useState<ParentChoice | null>(null)
  const [weekdays, setWeekdays] = useState(allWeekdays)
  const [every, setEvery] = useState("1")
  const create = useCreateRoutine()

  function reset() {
    setName("")
    setParent(null)
    setWeekdays(allWeekdays)
    setEvery("1")
    create.reset()
  }

  return (
    <>
      <Button type="button" onClick={() => dialog.current?.showModal()}>
        + Routine
      </Button>
      <dialog
        ref={dialog}
        aria-labelledby="new-routine-heading"
        className="fixed inset-0 m-auto max-h-[calc(100%-2rem)] w-[calc(100%-2rem)] max-w-sm overflow-y-auto rounded-lg border border-border bg-popover p-5 text-popover-foreground backdrop:bg-black/60"
        onCancel={(event) => {
          if (create.isPending) event.preventDefault()
        }}
        onClose={reset}
      >
        <PortalContainer.Provider value={dialog}>
        <form
          className="space-y-4 text-sm"
          onSubmit={(event) => {
            event.preventDefault()
            const interval = Number(every)
            if (
              !name.trim() ||
              !parent ||
              create.isPending ||
              !Number.isSafeInteger(interval) ||
              interval < 1
            )
              return
            create.mutate(
              {
                name: name.trim(),
                parent: { kind: parent.kind, id: parent.id },
                weekdays,
                every_n_weeks: interval,
              },
              {
                onSuccess: () => dialog.current?.close(),
              }
            )
          }}
        >
          <h2 id="new-routine-heading" className="text-lg font-semibold">
            New routine
          </h2>
          <label className="block space-y-1">
            <span>Name</span>
            <input
              autoFocus
              className="field-control"
              required
              value={name}
              onChange={(event) => setName(event.currentTarget.value)}
            />
          </label>
          <div className="space-y-1">
            <span>Belongs to</span>
            <ParentPicker
              label="Belongs to"
              value={parent}
              onChange={(_, choice) => setParent(choice)}
              disabled={create.isPending}
            />
          </div>
          <div className="space-y-1">
            <span>Weekdays</span>
            <WeekdayToggles
              value={weekdays}
              onChange={setWeekdays}
              disabled={create.isPending}
            />
          </div>
          <label className="flex items-center gap-2">
            Every{" "}
            <input
              aria-label="Repeat every N weeks"
              className="field-control max-w-20"
              type="number"
              min={1}
              max={Number.MAX_SAFE_INTEGER}
              value={every}
              onChange={(event) => setEvery(event.currentTarget.value)}
              required
            />{" "}
            weeks
          </label>
          {create.error && (
            <p className="field-error" role="alert">
              {create.error.message}
            </p>
          )}
          <div className="flex justify-end gap-2">
            <Button
              type="button"
              variant="outline"
              disabled={create.isPending}
              onClick={() => dialog.current?.close()}
            >
              Cancel
            </Button>
            <Button
              type="submit"
              disabled={create.isPending || !parent || !name.trim()}
            >
              Create routine
            </Button>
          </div>
        </form>
        </PortalContainer.Provider>
      </dialog>
    </>
  )
}
