import { useState } from "react"
import { Button } from "@workspace/ui/components/button"
import type { RoutineDetail, UpdateRoutine } from "@/lib/api-types"
import { WeekdayToggles } from "./weekday-toggles"

export function ScheduleEditor({
  routine,
  saving,
  onSave,
}: {
  routine: RoutineDetail
  saving: boolean
  onSave: (patch: UpdateRoutine) => void
}) {
  const [days, setDays] = useState(routine.weekdays)
  const [interval, setInterval] = useState(String(routine.every_n_weeks))
  const [time, setTime] = useState(routine.time ?? "")
  const every = Number(interval)
  const changed =
    days.join() !== routine.weekdays.join() ||
    every !== routine.every_n_weeks ||
    time !== (routine.time ?? "")

  return (
    <form
      className="space-y-2 border-t border-border py-2 text-sm"
      onSubmit={(event) => {
        event.preventDefault()
        if (!changed || saving || !Number.isSafeInteger(every) || every < 1)
          return
        onSave({ weekdays: days, every_n_weeks: every, time: time || null })
      }}
    >
      <p className="text-muted-foreground">Schedule</p>
      <WeekdayToggles value={days} onChange={setDays} disabled={saving} />
      <label className="flex items-center gap-2">
        Every{" "}
        <input
          aria-label="Repeat every N weeks"
          className="field-control max-w-20"
          type="number"
          min={1}
          max={Number.MAX_SAFE_INTEGER}
          required
          value={interval}
          disabled={saving}
          onChange={(event) => setInterval(event.currentTarget.value)}
        />{" "}
        weeks
      </label>
      <label className="flex items-center justify-between gap-2 text-muted-foreground">
        Time (optional)
        <input
          aria-label="Time (optional)"
          className="field-control max-w-32"
          type="time"
          value={time}
          disabled={saving}
          onChange={(event) => setTime(event.currentTarget.value)}
        />
      </label>
      {changed && (
        <Button type="submit" variant="outline" disabled={saving}>
          Save schedule
        </Button>
      )}
    </form>
  )
}
