import { createFileRoute } from "@tanstack/react-router"
import { Button } from "@workspace/ui/components/button"
import { Check } from "lucide-react"
import {
  Breadcrumb,
  Comments,
  DetailLayout,
  KindIcon,
  MarkdownEditor,
  PinButton,
  PropertiesPanel,
  PropRow,
  StatusSelect,
  Title,
} from "@/components/detail"
import { ParentSelect } from "@/components/routine/parent-select"
import { ScheduleEditor } from "@/components/routine/schedule-editor"
import {
  tickLabels,
  WeekGrid,
  WeekGridLegend,
} from "@/components/routine/week-grid"
import {
  useClearTick,
  useDeleteRoutine,
  useRoutine,
  useSetTick,
  useUpdateRoutine,
} from "@/lib/api"
import type { DayTick, RoutineDetail, TickValue } from "@/lib/api-types"

export const Route = createFileRoute("/routines/$routineId")({
  component: RoutinePage,
})

const timeFormat = new Intl.DateTimeFormat(undefined, {
  hour: "2-digit",
  minute: "2-digit",
  hourCycle: "h23",
})

function scheduledToday(routine: RoutineDetail) {
  const date = new Date(routine.today.date)
  const weekday = date.getUTCDay() || 7
  if (!routine.weekdays.some((day) => day === weekday)) return false
  const mondayIndex = (day: string) =>
    Math.floor((Date.parse(day) / 86_400_000 + 3) / 7)
  return (
    (mondayIndex(routine.today.date) - mondayIndex(routine.anchor_date)) %
      routine.every_n_weeks ===
    0
  )
}

function RoutinePage() {
  const id = Number(Route.useParams().routineId)
  const { data: routine, error } = useRoutine(id)
  const update = useUpdateRoutine(id)
  const remove = useDeleteRoutine(id)
  const tick = useSetTick(id)
  const clear = useClearTick(id)
  if (!routine)
    return <p className="p-5">{error?.message ?? "Loading routine…"}</p>

  const { today } = routine
  const busy = tick.isPending || clear.isPending
  const tickTime = today.ticked_at
    ? timeFormat.format(new Date(today.ticked_at))
    : null
  const status = (
    <StatusSelect
      kind="routine"
      status={routine.status}
      disabled={update.isPending}
      onChange={(status) => update.mutate({ status })}
    />
  )

  function changeTick(date: string, value?: TickValue) {
    if (busy) return
    if (value) {
      clear.reset()
      tick.mutate({ date, value })
    } else {
      tick.reset()
      clear.mutate({ date })
    }
  }

  function cycle(day: DayTick) {
    if (day.value === "future") return
    if (!day.ticked_at) changeTick(day.date, "check")
    else if (day.value === "check") changeTick(day.date, "failed")
    else if (day.value === "failed") changeTick(day.date, "skipped")
    else changeTick(day.date)
  }

  return (
    <DetailLayout
      deletion={{
        kind: "routine",
        name: routine.name,
        parent: routine.parent,
        mutation: remove,
      }}
      mobilePropertiesLast
      breadcrumb={<Breadcrumb items={routine.breadcrumb} />}
      header={
        <>
          <div className="flex flex-wrap items-center gap-2.5">
            <KindIcon kind="routine" size={24} />
            <Title
              key={id}
              name={routine.name}
              onSave={(name) => update.mutateAsync({ name })}
            />
            {status}
          </div>
          {update.error && (
            <p className="field-error" role="alert">
              {update.error.message}
            </p>
          )}
        </>
      }
      description={
        <p className="flex items-baseline gap-2 text-sm text-muted-foreground">
          <KindIcon kind="routine" />
          <span>
            <span className="font-medium text-foreground">
              {routine.schedule_text}
              {routine.time && ` · ${routine.time}`}
            </span>{" "}
            · shows in Focus on these days, an unticked day fails at 23:59
          </span>
        </p>
      }
      properties={
        <PropertiesPanel>
          <PropRow label="Status">{status}</PropRow>
          <ScheduleEditor
            key={`${id}:${routine.weekdays.join()}:${routine.every_n_weeks}:${routine.time}`}
            routine={routine}
            saving={update.isPending}
            onSave={(patch) => update.mutate(patch)}
          />
          <PropRow label="Belongs to">
            <span className="block max-w-40">
              <ParentSelect
                value={routine.parent}
                disabled={update.isPending}
                onChange={(parent) => {
                  if (parent) update.mutate({ parent })
                }}
              />
            </span>
          </PropRow>
          <PropRow label="Focus pin">
            <PinButton
              pinned={routine.pinned}
              disabled={update.isPending}
              onChange={(pinned) => update.mutate({ pinned })}
            />
          </PropRow>
          <PropRow label="Today">
            {tickLabels[today.value]}
            {tickTime && ` · ${tickTime}`}
          </PropRow>
          <PropRow label="Created">
            {new Date(routine.created_at).toLocaleDateString()}
          </PropRow>
        </PropertiesPanel>
      }
      comments={<Comments key={id} kind="routines" id={id} />}
    >
      {today.value === "check" ? (
        <div className="mb-4 flex flex-wrap items-center gap-2 rounded-md border border-emerald-500/25 bg-emerald-500/10 px-3 py-2 text-sm">
          <Check
            size={17}
            className="text-[var(--meta-green)]"
            aria-hidden="true"
          />
          <span>Done today{tickTime && ` at ${tickTime}`}</span>
          <Button
            type="button"
            variant="outline"
            size="sm"
            className="ml-auto"
            disabled={busy}
            onClick={() => changeTick(today.date)}
          >
            Undo
          </Button>
        </div>
      ) : (
        scheduledToday(routine) && (
          <Button
            type="button"
            className="mb-4"
            disabled={busy}
            onClick={() => changeTick(today.date, "check")}
          >
            <Check aria-hidden="true" /> Mark done
          </Button>
        )
      )}
      {(tick.error || clear.error) && (
        <p className="field-error mb-3" role="alert">
          {(tick.error ?? clear.error)?.message}
        </p>
      )}
      <dl className="mb-6 grid max-w-lg grid-cols-3 gap-2">
        {[
          ["In a row", routine.streak],
          [
            "Done, last 5 weeks",
            `${routine.done_5w.done}/${routine.done_5w.total}`,
          ],
          [
            "Success rate",
            routine.success_rate === null
              ? "—"
              : `${Math.round(routine.success_rate * 100)}%`,
          ],
        ].map(([label, value]) => (
          <div
            key={label}
            className="flex flex-col-reverse justify-end gap-1 rounded-lg border border-border bg-card p-2.5 sm:p-3"
          >
            <dt className="text-xs text-muted-foreground">{label}</dt>
            <dd className="text-xl font-bold tabular-nums sm:text-2xl">
              {value}
            </dd>
          </div>
        ))}
      </dl>
      <section aria-labelledby="routine-calendar" className="mb-6">
        <div className="mb-2 flex flex-wrap items-baseline gap-x-3 gap-y-1">
          <h2 className="font-semibold" id="routine-calendar">
            Last 5 weeks
          </h2>
          <p className="text-xs text-muted-foreground">
            Select a day to cycle through done, failed, skipped and clear.
          </p>
        </div>
        <WeekGrid
          days={routine.days}
          today={today.date}
          onDayClick={cycle}
          busy={busy}
        />
        <WeekGridLegend />
      </section>
      <MarkdownEditor
        key={id}
        value={routine.description}
        onSave={(description) => update.mutateAsync({ description })}
      />
    </DetailLayout>
  )
}
