import { ChevronRight } from "lucide-react"
import type { Breadcrumb as Crumbs } from "@/lib/api-types"
import { KindIcon } from "./kind-icon"
import { TicketLink } from "./ticket-link"

export function Breadcrumb({ items }: { items: Crumbs }) {
  if (!items.length) return null
  return (
    <nav className="breadcrumb" aria-label="Breadcrumb">
      <ol>
        {items.map((crumb, index) => {
          const { kind, key, name } = crumb
          const label = (
            <>
              <KindIcon kind={kind} size={13} />
              {name}
            </>
          )
          return (
            <li key={key}>
              {index > 0 && <ChevronRight size={12} aria-hidden="true" />}
              <TicketLink ticket={crumb}>{label}</TicketLink>
            </li>
          )
        })}
      </ol>
    </nav>
  )
}
