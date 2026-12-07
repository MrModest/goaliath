import { createFileRoute, Link } from "@tanstack/react-router"
import { ChevronRight } from "lucide-react"
import { KindIcon, PinButton, StatusBadge, StatusSelect } from "@/components"
import { NewRoutineDialog } from "@/components/routine/new-routine-dialog"
import { WeekGrid } from "@/components/routine/week-grid"
import { useRoutines, useUpdateRoutine } from "@/lib/api"
import type { DateStr, RoutineRow } from "@/lib/api-types"

export const Route = createFileRoute("/routines/")({ component: RoutinesPage })

function RoutinesPage() {
  const { data, error } = useRoutines()
  const building =
    data?.groups.find(({ status }) => status === "building")?.routines ?? []
  const scheduled = building.filter(({ scheduled_today }) => scheduled_today)
  const checked = scheduled.filter(
    ({ today }) => today.value === "check"
  ).length

  return (
    <div className="mx-auto max-w-7xl p-4 md:p-8">
      <header className="mb-5 flex flex-wrap items-start justify-between gap-3">
        <div>
          <h1 className="text-2xl font-bold">Routines</h1>
          {data && (
            <p className="mt-1 text-sm text-muted-foreground">
              {building.length} building · Today {checked} of {scheduled.length}{" "}
              done
            </p>
          )}
        </div>
        <NewRoutineDialog />
      </header>
      {!data && (
        <p className="text-sm text-muted-foreground">
          {error?.message ?? "Loading routines…"}
        </p>
      )}
      {data && !data.groups.length && (
        <p className="text-sm text-muted-foreground">No routines yet.</p>
      )}
      {!!data?.groups.length && (
        <table className="w-full border-collapse text-sm max-md:block">
          <thead className="max-md:sr-only">
            <tr className="border-b border-border text-left text-xs text-muted-foreground">
              <th scope="col" className="pr-2 pb-2 font-medium">
                Routine
              </th>
              <th scope="col" className="pr-2 pb-2 font-medium">
                Belongs to
              </th>
              <th
                scope="col"
                className="pr-2 pb-2 font-medium whitespace-nowrap"
              >
                This week
              </th>
              <th scope="col" className="pr-2 pb-2 font-medium">
                Streak
              </th>
              <th scope="col" className="pr-2 pb-2 font-medium">
                Status
              </th>
              <th scope="col" className="pb-2 font-medium whitespace-nowrap">
                Focus pin
              </th>
            </tr>
          </thead>
          {data.groups.map(({ status, routines }) => (
            <tbody key={status} className="max-md:block">
              <tr className="max-md:block">
                <th
                  scope="rowgroup"
                  colSpan={6}
                  className="pt-4 pb-2 text-left font-normal max-md:block"
                >
                  <StatusBadge status={status} />{" "}
                  <span className="ml-1 text-xs text-muted-foreground">
                    {routines.length}
                  </span>
                </th>
              </tr>
              {routines.map((routine) => (
                <RoutineListRow
                  key={routine.id}
                  routine={routine}
                  today={data.today}
                />
              ))}
            </tbody>
          ))}
        </table>
      )}
    </div>
  )
}

function RoutineListRow({
  routine,
  today,
}: {
  routine: RoutineRow
  today: DateStr
}) {
  const update = useUpdateRoutine(routine.id)
  const parent = routine.breadcrumb.at(-1)

  return (
    <tr className="border-b border-border max-md:grid max-md:grid-cols-[minmax(0,1fr)_auto_auto] max-md:items-center max-md:gap-x-2 max-md:gap-y-2 max-md:px-2 max-md:py-3">
      <td className="min-w-0 md:py-2 md:pr-3">
        <Link
          className="flex items-center gap-2 hover:underline"
          to="/routines/$routineId"
          params={{ routineId: String(routine.id) }}
        >
          <KindIcon kind="routine" size={18} />
          <span className="min-w-0 [overflow-wrap:anywhere]">
            <span className="block font-medium">{routine.name}</span>
            <span className="block text-xs text-muted-foreground">
              {routine.schedule_text}
              {routine.time ? ` · ${routine.time}` : ""}
            </span>
          </span>
          <ChevronRight
            className="ml-auto shrink-0 text-muted-foreground md:hidden"
            size={14}
            aria-hidden="true"
          />
        </Link>
        {update.error && (
          <p className="field-error" role="alert">
            {update.error.message}
          </p>
        )}
      </td>
      <td className="min-w-0 text-xs text-muted-foreground max-md:col-span-3 max-md:col-start-1 max-md:row-start-3 max-md:pl-6 md:pr-3">
        {parent && (
          <Link
            {...(parent.kind === "goal"
              ? ({
                  to: "/goals/$goalId",
                  params: { goalId: String(parent.id) },
                } as const)
              : ({
                  to: "/projects/$projectId",
                  params: { projectId: String(parent.id) },
                } as const))}
            className="inline-flex items-center gap-1 hover:underline"
          >
            <KindIcon kind={parent.kind} color={parent.color} size={13} />
            <span className="min-w-0 [overflow-wrap:anywhere]">
              {parent.name}
            </span>
          </Link>
        )}
      </td>
      <td className="max-md:col-start-1 max-md:row-start-2 max-md:pl-6 md:pr-3">
        <WeekGrid days={routine.week} today={today} />
      </td>
      <td className="text-xs whitespace-nowrap text-muted-foreground max-md:col-span-2 max-md:col-start-2 max-md:row-start-2 md:pr-3">
        {routine.streak} in a row
      </td>
      <td className="max-md:col-start-2 max-md:row-start-1 md:pr-2">
        <StatusSelect
          kind="routine"
          status={routine.status}
          disabled={update.isPending}
          onChange={(status) => update.mutate({ status })}
        />
      </td>
      <td className="max-md:col-start-3 max-md:row-start-1">
        <PinButton
          pinned={routine.pinned}
          disabled={update.isPending}
          onChange={(pinned) => update.mutate({ pinned })}
        />
      </td>
    </tr>
  )
}
