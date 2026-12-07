import { Check, ChevronDown, Minus } from "lucide-react"
import type { StepStatus } from "@/lib/api-types"
import { statusLabels } from "./status"

const next: Record<StepStatus, StepStatus> = {
  todo: "wip",
  wip: "done",
  done: "todo",
  skip: "todo",
}

export function StepCircle({
  status,
  onChange,
  disabled,
}: {
  status: StepStatus
  onChange: (status: StepStatus) => void
  disabled?: boolean
}) {
  return (
    <span className="step-control">
      <button
        type="button"
        className="step-circle"
        data-status={status}
        disabled={disabled}
        aria-label={`Step: ${statusLabels[status]}. Set to ${statusLabels[next[status]]}`}
        onClick={() => onChange(next[status])}
      >
        {status === "done" && (
          <Check size={12} aria-hidden="true" strokeWidth={3} />
        )}
        {status === "skip" && <Minus size={12} aria-hidden="true" />}
      </button>
      <span className="step-options">
        <ChevronDown size={12} aria-hidden="true" />
        <select
          aria-label="Step status options"
          value={status}
          disabled={disabled}
          onChange={(event) => onChange(event.target.value as StepStatus)}
        >
          {(["todo", "wip", "done", "skip"] as const).map((value) => (
            <option key={value} value={value}>
              {statusLabels[value]}
            </option>
          ))}
        </select>
      </span>
    </span>
  )
}
