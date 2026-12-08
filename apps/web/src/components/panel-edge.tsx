import { ChevronRight } from "lucide-react"

/** The hover line and round chevron button on the left border of a collapsible right panel. */
export function PanelEdge({
  collapsed,
  onToggle,
}: {
  collapsed: boolean
  onToggle: () => void
}) {
  const label = collapsed ? "Expand" : "Collapse"
  return (
    <div className="panel-edge">
      <button
        type="button"
        className="panel-edge-button"
        aria-label={label}
        aria-expanded={!collapsed}
        title={label}
        onClick={onToggle}
      >
        <ChevronRight size={14} />
      </button>
    </div>
  )
}
