import { Link, useNavigate } from "@tanstack/react-router"
import { useEffect, type ReactNode } from "react"
import type { ItemRef, TicketKind } from "@/lib/api-types"

/** A router link to a ticket's page, by kind and key. */
export function TicketLink({
  ticket: { kind, key },
  className,
  children,
}: {
  ticket: ItemRef
  className?: string
  children: ReactNode
}) {
  switch (kind) {
    case "goal":
      return <Link to="/goals/$goalId" params={{ goalId: key }} className={className}>{children}</Link>
    case "project":
      return <Link to="/projects/$projectId" params={{ projectId: key }} className={className}>{children}</Link>
    case "task":
      return <Link to="/tasks/$taskId" params={{ taskId: key }} className={className}>{children}</Link>
    case "routine":
      return <Link to="/routines/$routineId" params={{ routineId: key }} className={className}>{children}</Link>
  }
}

/**
 * The loaded ticket when it is of the route's kind. Otherwise, such as `/tasks/G-14` (a key's
 * prefix doesn't decide its type), redirects to the ticket's own route and returns undefined.
 */
export function useTicketRoute<T extends ItemRef>(kind: TicketKind, ticket: T | undefined): T | undefined {
  const navigate = useNavigate()
  const other = ticket && ticket.kind !== kind ? ticket : undefined
  useEffect(() => {
    if (!other) return
    const { key } = other
    const params = { goal: { goalId: key }, project: { projectId: key }, task: { taskId: key }, routine: { routineId: key } }
    const to = { goal: "/goals/$goalId", project: "/projects/$projectId", task: "/tasks/$taskId", routine: "/routines/$routineId" } as const
    void navigate({ to: to[other.kind], params: params[other.kind] as never, replace: true })
  }, [other, navigate])
  return other ? undefined : ticket
}
