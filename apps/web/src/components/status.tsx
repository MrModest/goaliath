import { ChevronDown } from "lucide-react"
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
} from "@workspace/ui/components/select"
import type {
  GoalStatus,
  ProjectStatus,
  TaskStatus,
  RoutineStatus,
  StepStatus,
} from "@/lib/api-types"

const taskStatuses = [
  "backlog",
  "todo",
  "in_progress",
  "paused",
  "blocked",
  "done",
  "cancelled",
] as const
/** Every status of each kind, in picker order. */
export const statuses = {
  goal: [
    "draft",
    "formalized",
    "in_progress",
    "paused",
    "blocked",
    "done",
    "cancelled",
  ],
  project: ["backlog", "draft", ...taskStatuses.slice(1)],
  task: taskStatuses,
  routine: ["draft", "building", "paused", "accomplished", "failed"],
  step: ["todo", "wip", "done", "skip"],
} as const

type ByKind = {
  goal: GoalStatus
  project: ProjectStatus
  task: TaskStatus
  routine: RoutineStatus
  step: StepStatus
}
type Status = ByKind[keyof ByKind]

export const statusLabels: Record<Status, string> = {
  draft: "Draft",
  formalized: "Formalized",
  backlog: "Backlog",
  todo: "To do",
  in_progress: "In progress",
  paused: "Paused",
  blocked: "Blocked",
  done: "Done",
  cancelled: "Cancelled",
  building: "Building",
  accomplished: "Accomplished",
  failed: "Failed",
  wip: "In progress",
  skip: "Skipped",
}

export function StatusBadge({ status }: { status: Status }) {
  return (
    <span className="status-badge" data-status={status}>
      {statusLabels[status]}
    </span>
  )
}

export function StatusSelect<K extends keyof ByKind>({
  kind,
  status,
  onChange,
  disabled,
  options,
}: {
  kind: K
  status: NoInfer<ByKind[K]>
  onChange: (status: NoInfer<ByKind[K]>) => void
  disabled?: boolean
  options?: readonly NoInfer<ByKind[K]>[]
}) {
  return (
    <Select
      value={status}
      disabled={disabled}
      onValueChange={(value) => {
        if (value && value !== status) onChange(value as ByKind[K])
      }}
    >
      <SelectTrigger
        variant="bare"
        chevron={false}
        aria-label={`${kind} status: ${statusLabels[status]}`}
        className="status-select"
      >
        <span className="status-badge" data-status={status}>
          {statusLabels[status]}
          <ChevronDown size={12} strokeWidth={2.5} aria-hidden="true" />
        </span>
      </SelectTrigger>
      <SelectContent>
        {(options ?? statuses[kind]).map((option) => (
          <SelectItem key={option} value={option}>
            <StatusBadge status={option} />
          </SelectItem>
        ))}
      </SelectContent>
    </Select>
  )
}
