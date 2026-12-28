import { createFileRoute } from "@tanstack/react-router"
import { Button } from "@workspace/ui/components/button"
import { Check } from "lucide-react"
import {
  Breadcrumb,
  Comments,
  DetailLayout,
  KindIcon,
  Links,
  MarkdownEditor,
  PinButton,
  PropertiesPanel,
  PropRow,
  StatusSelect,
  Title,
  useTicketRoute,
} from "@/components/detail"
import { LabelPicker, ParentPicker } from "@/components"
import { RealmProperty } from "@/components/realms"
import { ScheduleEditor } from "@/components/routine/schedule-editor"
import {
  tickLabels,
  WeekGrid,
  WeekGridLegend,
} from "@/components/routine/week-grid"
import {
  scheduledToday,
  useDeleteTicket,
  useRoutine,
  useSetTick,
  useUpdateRoutine,
} from "@/lib/api"
import type { DayTick } from "@/lib/api-types"

export const Route = createFileRoute("/routines/$routineId")({
  component: RoutinePage,
})

const timeFormat = new Intl.DateTimeFormat(undefined, {
  hour: "2-digit",
  minute: "2-digit",
  hourCycle: "h23",
})

function RoutinePage() {
  const key = Route.useParams().routineId
  const { data, error } = useRoutine(key)
  const routine = useTicketRoute("routine", data)
  const update = useUpdateRoutine(key)
  const remove = useDeleteTicket(key)
  const tick = useSetTick(key)
  if (!routine)
    return <p className="p-5">{error?.message ?? "Loading routine…"}</p>

  const { today } = routine
  const tickTime = today.ticked_at
    ? timeFormat.format(new Date(today.ticked_at))
    : null
  const status = (
    <StatusSelect
      kind="routine"
      status={routine.status}
      onChange={(status) => update.mutate({ status })}
    />
  )

  function cycle(day: DayTick) {
    if (day.value === "future") return
    const value =
      day.value === "success" ? "fail" : day.value === "fail" ? "skip" : "success"
    tick.mutate({ date: day.date, value })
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
              key={key}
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
            · shows in Focus on scheduled days when pinned and building
          </span>
        </p>
      }
      properties={
        <PropertiesPanel>
          <PropRow label="Status">{status}</PropRow>
          <ScheduleEditor
            key={`${key}:${routine.weekdays.join()}:${routine.every_n_weeks}:${routine.time}`}
            routine={routine}
            saving={update.isPending}
            onSave={(patch) => update.mutate(patch)}
          />
          <PropRow label="Realm">
            <RealmProperty ticket={{ ...routine, parent: true }} onMove={() => {}} />
          </PropRow>
          <PropRow label="Belongs to">
            <ParentPicker
              label="Belongs to"
              realm={routine.realm}
              value={routine.breadcrumb.at(-1) ?? null}
              onChange={(parent) => {
                if (parent) update.mutate({ parent })
              }}
              className="w-full"
            />
          </PropRow>
          <PropRow label="Focus pin">
            <PinButton
              pinned={routine.pinned}
              onChange={(pinned) => update.mutate({ pinned })}
            />
          </PropRow>
          <PropRow label="Today">
            {tickLabels[today.value]}
            {tickTime && ` · ${tickTime}`}
          </PropRow>
          <PropRow label="Labels">
            <LabelPicker inlineEdit value={routine.labels} onChange={(labels) => update.mutate({ labels })} />
          </PropRow>
          <PropRow label="Spaces">
            <LabelPicker
              inlineEdit
              kind="space"
              value={routine.spaces}
              inherited={routine.inherited_spaces}
              onChange={(spaces) => update.mutate({ spaces })}
            />
          </PropRow>
          <PropRow label="Created">
            {new Date(routine.created_at).toLocaleDateString()}
          </PropRow>
        </PropertiesPanel>
      }
      comments={<Comments key={key} ticket={key} />}
    >
      {today.value === "success" ? (
        <div className="mb-4 flex flex-wrap items-center gap-2 rounded-md border border-emerald-500/25 bg-emerald-500/10 px-3 py-2 text-sm">
          <Check
            size={17}
            className="text-[var(--meta-green)]"
            aria-hidden="true"
          />
          <span>Success today{tickTime && ` at ${tickTime}`}</span>
          <Button
            type="button"
            variant="outline"
            size="sm"
            className="ml-auto"
            onClick={() => tick.mutate({ date: today.date, value: "skip" })}
          >
            Undo
          </Button>
        </div>
      ) : (
        scheduledToday(routine) && (
          <Button
            type="button"
            className="mb-4"
            onClick={() => tick.mutate({ date: today.date, value: "success" })}
          >
            <Check aria-hidden="true" /> Mark success
          </Button>
        )
      )}
      {tick.error && (
        <p className="field-error mb-3" role="alert">
          {tick.error.message}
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
            Select a day to cycle through success, fail and skip.
          </p>
        </div>
        <WeekGrid
          days={routine.days}
          today={today.date}
          onDayClick={cycle}
        />
        <WeekGridLegend />
      </section>
      <MarkdownEditor
        key={key}
        value={routine.description}
        onSave={(description) => update.mutateAsync({ description })}
      />
      <Links key={key} owner={key} links={routine.links} />
    </DetailLayout>
  )
}
