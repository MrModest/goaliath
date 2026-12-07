import { Link } from "@tanstack/react-router"
import { ChevronRight } from "lucide-react"
import type { Breadcrumb as Crumbs } from "@/lib/api-types"
import { KindIcon } from "./kind-icon"

export function Breadcrumb({ items }: { items: Crumbs }) {
  if (!items.length) return null
  return (
    <nav className="breadcrumb" aria-label="Breadcrumb">
      <ol>
        {items.map(({ kind, id, name, color }, index) => {
          const label = (
            <>
              <KindIcon kind={kind} color={color} size={13} />
              {name}
            </>
          )
          return (
            <li key={`${kind}:${id}`}>
              {index > 0 && <ChevronRight size={12} aria-hidden="true" />}
              {kind === "goal" ? (
                <Link to="/goals/$goalId" params={{ goalId: String(id) }}>
                  {label}
                </Link>
              ) : (
                <Link
                  to="/projects/$projectId"
                  params={{ projectId: String(id) }}
                >
                  {label}
                </Link>
              )}
            </li>
          )
        })}
      </ol>
    </nav>
  )
}
