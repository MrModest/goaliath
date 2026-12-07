import { Check, ChevronDown, Minus } from "lucide-react"
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
} from "@workspace/ui/components/select"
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
      <Select
        value={status}
        disabled={disabled}
        onValueChange={(value) => {
          if (value && value !== status) onChange(value as StepStatus)
        }}
      >
        <SelectTrigger
          variant="bare"
          chevron={false}
          className="step-options"
          aria-label="Step status options"
        >
          <ChevronDown size={12} aria-hidden="true" />
        </SelectTrigger>
        <SelectContent>
          {(["todo", "wip", "done", "skip"] as const).map((value) => (
            <SelectItem key={value} value={value}>
              <span className="step-circle" data-status={value} aria-hidden="true">
                {value === "done" && <Check size={12} strokeWidth={3} />}
                {value === "skip" && <Minus size={12} />}
              </span>
              {statusLabels[value]}
            </SelectItem>
          ))}
        </SelectContent>
      </Select>
    </span>
  )
}
