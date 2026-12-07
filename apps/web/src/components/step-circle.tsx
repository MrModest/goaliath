import { Check, Minus } from "lucide-react"
import type { StepStatus } from "@/lib/api-types"
import { pop } from "@/lib/motion"
import { statusLabels } from "./status"

const next: Record<StepStatus, StepStatus> = {
  todo: "wip",
  wip: "done",
  done: "skip",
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
        onClick={(event) => {
          if (next[status] === "done") pop(event.currentTarget)
          onChange(next[status])
        }}
      >
        {status === "skip" ? (
          <Minus size={12} aria-hidden="true" />
        ) : (
          <Check className="step-check" size={12} aria-hidden="true" strokeWidth={3} />
        )}
      </button>
    </span>
  )
}
