import { Link } from "@tanstack/react-router"
import { Check, X } from "lucide-react"
import { DueChip } from "@/components"
import { PanelEdge } from "@/components/panel-edge"
import { usePersistedFlag } from "@/lib/persisted-flag"
import type { FocusView } from "@/lib/api"
import type { DateStr, EffectiveTick } from "@/lib/api-types"

const weekdays = [
  "Monday",
  "Tuesday",
  "Wednesday",
  "Thursday",
  "Friday",
  "Saturday",
  "Sunday",
]
const tickLabels: Record<EffectiveTick, string> = {
  success: "Success",
  fail: "Fail",
  skip: "Skip",
  pending: "Pending",
  future: "Future",
}

export function FocusRail({
  rail,
  today,
}: {
  rail: FocusView["rail"]
  today: DateStr
}) {
  const [collapsed, setCollapsed] = usePersistedFlag("goaliath.focus-rail-collapsed")
  return (
    <aside className="focus-rail" data-collapsed={collapsed} aria-label="Focus outlook">
      <PanelEdge collapsed={collapsed} onToggle={() => setCollapsed(!collapsed)} />
      <div className="focus-rail-clip"><div className="focus-rail-body">
      <section aria-labelledby="focus-week">
        <h2 id="focus-week">Pinned routines this week</h2>
        {rail.routines.length ? (
          <>
            <div className="focus-week-header" aria-hidden="true">
              {weekdays.map((day) => (
                <span key={day}>{day[0]}</span>
              ))}
            </div>
            <ul className="focus-week">
              {rail.routines.map(({ id, name, week }) => (
                <li key={id} className="focus-week-row">
                  <Link
                    to="/routines/$routineId"
                    params={{ routineId: String(id) }}
                    title={name}
                  >
                    {name}
                  </Link>
                  <ul className="focus-week-grid">
                    {week.map(({ date, value }, index) => {
                      const label = `${weekdays[index]}${date === today ? " (today)" : ""}: ${tickLabels[value]}`
                      return (
                        <li
                          key={date}
                          className="focus-tick"
                          data-value={value}
                          data-today={date === today}
                          title={label}
                        >
                          <span className="sr-only">{label}</span>
                          {value === "success" && (
                            <Check
                              size={12}
                              strokeWidth={3}
                              aria-hidden="true"
                            />
                          )}
                          {value === "fail" && (
                            <X size={12} aria-hidden="true" />
                          )}
                        </li>
                      )
                    })}
                  </ul>
                </li>
              ))}
            </ul>
          </>
        ) : (
          <p className="focus-empty">No pinned routines.</p>
        )}
      </section>
      <section aria-labelledby="focus-upcoming">
        <h2 id="focus-upcoming">Steps coming up</h2>
        {rail.coming_up.length ? (
          <ul className="focus-upcoming">
            {rail.coming_up.map((step) => (
              <li key={step.id}>
                <Link
                  to="/tasks/$taskId"
                  params={{ taskId: String(step.task.id) }}
                >
                  {step.text}
                </Link>
                <DueChip due={step.due} today={today} />
              </li>
            ))}
          </ul>
        ) : (
          <p className="focus-empty">No steps due in the next 30 days.</p>
        )}
      </section>
      </div></div>
    </aside>
  )
}
