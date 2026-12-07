import { ChevronDown } from "lucide-react"
import type {
  GoalStatus,
  ProjectStatus,
  TaskStatus,
  RoutineStatus,
  StepStatus,
} from "@/lib/api-types"

const taskStatuses = [
  "todo",
  "in_progress",
  "paused",
  "blocked",
  "done",
  "cancelled",
] as const
const statuses = {
  goal: [
    "draft",
    "formalized",
    "in_progress",
    "paused",
    "blocked",
    "done",
    "cancelled",
  ],
  project: ["draft", ...taskStatuses],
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
    <span className="status-select">
      <span className="status-badge" data-status={status} aria-hidden="true">
        {statusLabels[status]}
        <ChevronDown size={11} />
      </span>
      <select
        aria-label={`${kind} status`}
        value={status}
        disabled={disabled}
        onChange={(event) => onChange(event.target.value as ByKind[K])}
      >
        {(options ?? statuses[kind]).map((option) => (
          <option key={option} value={option}>
            {statusLabels[option]}
          </option>
        ))}
      </select>
    </span>
  )
}
