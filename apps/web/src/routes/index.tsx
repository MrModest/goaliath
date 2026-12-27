import { useEffect, useMemo, useState } from "react"
import { createFileRoute, Link } from "@tanstack/react-router"
import { CalendarDays, Pin } from "lucide-react"
import { KindIcon } from "@/components"
import { useFocus, useSidebar } from "@/lib/api"
import { useListMotion } from "@/lib/motion"
import { EnvironmentIcon } from "@/components/environment-icon"
import { FocusRoutineCard, FocusTaskCard, routineOpen } from "@/components/focus/cards"
import { FocusRail } from "@/components/focus/rail"
import "@/components/focus/focus.css"

export const Route = createFileRoute("/")({
  // `env` is an environment's UUID; anything else (an old numeric id) is dropped.
  validateSearch: (search: Record<string, unknown>): { env?: string } => {
    const env = search.env
    return typeof env === "string" && /^[0-9a-f]{8}-[0-9a-f]{4}-7[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/.test(env)
      ? { env }
      : {}
  },
  component: FocusPage,
})

const dateFormat = new Intl.DateTimeFormat(undefined, {
  weekday: "long",
  month: "short",
  day: "numeric",
  timeZone: "UTC",
})

function pinHoveredStep(event: KeyboardEvent) {
  if (
    event.key.toLowerCase() !== "p" ||
    event.repeat ||
    event.isComposing ||
    event.defaultPrevented ||
    event.metaKey ||
    event.ctrlKey ||
    event.altKey
  )
    return

  const target = event.target
  if (
    target instanceof HTMLElement &&
    (target.isContentEditable || target.closest("input, textarea, select"))
  )
    return
  if (
    document.querySelector("dialog[open], [role='dialog'][aria-modal='true']")
  )
    return

  const pin = document.querySelector<HTMLButtonElement>(
    ".focus-step:hover .pin-button"
  )
  if (pin) {
    event.preventDefault()
    pin.click()
  }
}

function FocusPage() {
  const { env } = Route.useSearch()
  const [showDone, setShowDone] = useState(false)
  const [writeError, setWriteError] = useState<string>()
  const { data: sidebar } = useSidebar()
  const { data: all, error, isPending, refetch } = useFocus({ show_done: true })
  const environments = sidebar?.environments ?? []
  // Same semantics as the server's `env` filter: steps only; routines are unfiltered.
  const data = useMemo(() => {
    if (!all || !env) return all
    const byEnv = <T extends { environment_ids: string[] }>(steps: T[]) =>
      steps.filter((step) => step.environment_ids.includes(env))
    const groups = (list: typeof all.due) =>
      list
        .map((group) => ({ ...group, steps: byEnv(group.steps) }))
        .filter((group) => group.steps.length)
    return {
      ...all,
      due: groups(all.due),
      pinned: groups(all.pinned),
      rail: { ...all.rail, coming_up: byEnv(all.rail.coming_up) },
    }
  }, [all, env])
  const [sectionsList] = useListMotion()
  const [dueList] = useListMotion()
  const [routineList] = useListMotion()
  const [pinnedList] = useListMotion()

  useEffect(() => {
    window.addEventListener("keydown", pinHoveredStep)
    return () => window.removeEventListener("keydown", pinHoveredStep)
  }, [])

  const open = (step: { status: string }) =>
    step.status === "todo" || step.status === "wip"
  const due = data?.due.flatMap((group) => group.steps).filter(open) ?? []
  const overdue = data
    ? due.filter((step) => step.due && step.due < data.today).length
    : 0
  const routines =
    data?.routines
      .flatMap((group) => group.routines)
      .filter(routineOpen).length ?? 0
  const pinned =
    data?.pinned.flatMap((group) => group.steps).filter(open).length ?? 0
  // Empty sections are hidden; with "Show" on, a section stays while it still has done items to show.
  const showDue = due.length > 0 || (showDone && !!data?.due.length)
  const showRoutines = routines > 0 || (showDone && !!data?.routines.length)
  const showPinned = pinned > 0 || (showDone && !!data?.pinned.length)

  function reportError(error: Error) {
    setWriteError(error.message)
  }

  return (
    <div className="focus-page">
      <div className="focus-main">
        <header className="focus-header">
          <h1>Focus</h1>
          {data && (
            <p className="focus-summary">
              <time dateTime={data.today}>
                {dateFormat.format(new Date(data.today))}
              </time>
              <span data-overdue={overdue > 0}>{overdue} overdue</span>
              <span>{due.length - overdue} due today</span>
              <span>{routines} routines</span>
              <span>{pinned} pinned</span>
            </p>
          )}
        </header>

        <div className="focus-toolbar">
          <nav className="focus-filters" aria-label="Task environment">
            <Link
              to="/"
              search={{}}
              activeOptions={{ exact: true, includeSearch: true }}
            >
              Anywhere
            </Link>
            {environments.map((environment) => (
              <Link
                key={environment.id}
                to="/"
                search={{ env: environment.id }}
                activeOptions={{ exact: true, includeSearch: true }}
              >
                <span className="inline-flex items-center gap-1">
                  <EnvironmentIcon icon={environment.icon} color={environment.color} size={16} />
                  {environment.name}
                </span>
              </Link>
            ))}
          </nav>
          <div className="focus-visibility">
            Done {showDone ? "visible" : "hidden"} ·{" "}
            <button
              type="button"
              className="text-action"
              onClick={() => setShowDone(!showDone)}
            >
              {showDone ? "Hide" : "Show"}
            </button>
          </div>
        </div>

        {writeError && (
          <div className="focus-error" role="alert">
            <span>{writeError}</span>
            <button
              type="button"
              className="text-action"
              onClick={() => setWriteError(undefined)}
            >
              Dismiss
            </button>
          </div>
        )}
        {isPending && (
          <p className="focus-empty" role="status">
            Loading Focus…
          </p>
        )}
        {error && (
          <div className="focus-error" role="alert">
            <span>{error.message}</span>
            <button
              type="button"
              className="text-action"
              onClick={() => void refetch()}
            >
              Retry
            </button>
          </div>
        )}
        {data && (
          <div className="focus-sections" ref={sectionsList}>
            {!showDue && !showRoutines && !showPinned && (
              <p key="empty" className="focus-empty">Nothing to focus on right now.</p>
            )}
            {showDue && (
              <section key="due" aria-labelledby="focus-due">
                <h2 id="focus-due" className="focus-section-heading">
                  <CalendarDays size={14} aria-hidden="true" /> Due
                  <span>{due.length}</span>
                </h2>
                <div className="focus-cards" ref={dueList}>
                  {data.due.map((group) => (
                    <FocusTaskCard
                      key={group.task.key}
                      group={group}
                      today={data.today}
                      environments={environments}
                      showDone={showDone}
                      onError={reportError}
                    />
                  ))}
                </div>
              </section>
            )}
            {showRoutines && (
            <section key="routines" aria-labelledby="focus-routines">
              <h2 id="focus-routines" className="focus-section-heading">
                <KindIcon kind="routine" size={14} /> Routines today
                <span>{routines}</span>
              </h2>
              <div className="focus-cards" ref={routineList}>
                {data.routines.map((group) => (
                  <FocusRoutineCard
                    key={group.parent?.key ?? "none"}
                    group={group}
                    showDone={showDone}
                    onError={reportError}
                  />
                ))}
              </div>
            </section>
            )}
            {showPinned && (
              <section key="pinned" aria-labelledby="focus-pinned">
                <h2 id="focus-pinned" className="focus-section-heading">
                  <Pin size={14} aria-hidden="true" /> Pinned
                  <span>{pinned}</span>
                </h2>
                <div className="focus-cards" ref={pinnedList}>
                  {data.pinned.map((group) => (
                    <FocusTaskCard
                      key={group.task.key}
                      group={group}
                      today={data.today}
                      environments={environments}
                      showDone={showDone}
                      showPinAge
                      onError={reportError}
                    />
                  ))}
                </div>
              </section>
            )}
          </div>
        )}
      </div>
      {data && <FocusRail rail={data.rail} today={data.today} />}
    </div>
  )
}
