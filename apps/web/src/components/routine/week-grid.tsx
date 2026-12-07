import type { DateStr, DayTick, EffectiveTick } from "@/lib/api-types"

const weekdays = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"]
const dayStyle: Record<EffectiveTick, string> = {
  check: "border-emerald-700 bg-emerald-700 text-white",
  failed: "border-transparent bg-red-500/15 text-[var(--meta-red)]",
  missed: "border-dashed border-[var(--meta-red)] text-[var(--meta-red)]",
  skipped: "border-dashed border-muted-foreground/50 text-muted-foreground",
  pending: "border-border bg-background text-foreground",
  future: "border-transparent bg-muted text-muted-foreground opacity-55",
}
const glyph: Partial<Record<EffectiveTick, string>> = {
  check: "✓",
  failed: "✕",
  missed: "✕",
}

export const tickLabels: Record<EffectiveTick, string> = {
  check: "Done",
  failed: "Failed",
  missed: "Missed",
  skipped: "Skipped or unscheduled",
  pending: "Pending",
  future: "Future",
}

const manualDot = (
  <span
    aria-hidden="true"
    className="absolute -top-0.5 -right-0.5 size-2 rounded-full bg-amber-500 ring-2 ring-background"
  />
)
const dateLabel = new Intl.DateTimeFormat(undefined, {
  weekday: "long",
  month: "long",
  day: "numeric",
  year: "numeric",
  timeZone: "UTC",
})

export function WeekGrid({
  days,
  today,
  onDayClick,
  busy = false,
}: {
  days: DayTick[]
  today: DateStr
  onDayClick?: (day: DayTick) => void
  busy?: boolean
}) {
  return (
    <div
      className={`grid grid-cols-7 ${onDayClick ? "w-full max-w-96 gap-1.5" : "w-fit gap-1"}`}
      role="group"
      aria-label={onDayClick ? "Last five weeks" : "This week"}
      aria-busy={busy}
    >
      {onDayClick &&
        weekdays.map((day) => (
          <span key={day} className="text-center text-xs text-muted-foreground">
            {day}
          </span>
        ))}
      {days.map((day) => {
        const label = `${dateLabel.format(new Date(day.date))} · ${tickLabels[day.value]}${day.manual ? " · Changed by hand" : ""}`
        const style = `relative grid place-items-center border leading-none ${dayStyle[day.value]} ${day.date === today ? "ring-1 ring-foreground ring-offset-1 ring-offset-background" : ""}`
        return onDayClick ? (
          <button
            key={day.date}
            type="button"
            aria-label={label}
            aria-current={day.date === today ? "date" : undefined}
            title={label}
            className={`${style} aspect-square min-h-8 rounded-md text-sm focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring enabled:cursor-pointer enabled:hover:brightness-125`}
            disabled={day.value === "future"}
            aria-disabled={busy || undefined}
            onClick={() => {
              if (!busy) onDayClick(day)
            }}
          >
            <span className="absolute top-0.5 left-1 text-[10px]">
              {Number(day.date.slice(-2))}
            </span>
            <span className="pt-1 font-semibold" aria-hidden="true">
              {glyph[day.value]}
            </span>
            {day.manual && manualDot}
          </button>
        ) : (
          <span
            key={day.date}
            role="img"
            aria-label={label}
            title={label}
            className={`${style} size-4 rounded-sm text-[10px] md:size-[17px]`}
          >
            <span aria-hidden="true">{glyph[day.value]}</span>
            {day.manual && manualDot}
          </span>
        )
      })}
    </div>
  )
}

const legend = [
  ["check", "Done"],
  ["failed", "Failed"],
  ["missed", "Missed"],
  ["skipped", "Skipped"],
  ["pending", "Pending"],
  ["future", "Future"],
] as const

export function WeekGridLegend() {
  return (
    <ul className="mt-3 flex flex-wrap gap-x-3 gap-y-2 text-xs text-muted-foreground">
      {legend.map(([value, name]) => (
        <li key={value} className="flex items-center gap-1.5">
          <span
            aria-hidden="true"
            className={`grid size-4 place-items-center rounded-sm border text-[10px] ${dayStyle[value]}`}
          >
            {glyph[value]}
          </span>
          {name}
        </li>
      ))}
      <li className="flex items-center gap-1.5">
        <span className="relative size-4">{manualDot}</span>Changed by hand
      </li>
    </ul>
  )
}
