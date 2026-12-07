import { Check, ChevronDown, Minus } from "lucide-react"
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
} from "@workspace/ui/components/select"
import type { StepStatus } from "@/lib/api-types"
import { pop } from "@/lib/motion"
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
