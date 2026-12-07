import type { Progress, StepStatus } from "@/lib/api-types"

export function ProgressBar({
  progress,
  showCount = true,
}: {
  progress: Progress
  showCount?: boolean
}) {
  const { done, total } = progress
  return (
    <div className="progress">
      <progress
        max={total || 1}
        value={done}
        aria-label={`${done} of ${total} complete`}
      />
      {showCount && (
        <span aria-hidden="true">
          {done}/{total}
        </span>
      )}
    </div>
  )
}

export function StepSegments({
  statuses,
}: {
  statuses: readonly StepStatus[]
}) {
  if (!statuses.length) return null
  const done = statuses.filter(
    (status) => status === "done" || status === "skip"
  ).length
  return (
    <div
      className="step-segments"
      role="img"
      aria-label={`${done} of ${statuses.length} steps complete`}
    >
      {statuses.map((status, index) => (
        <span key={index} data-status={status} />
      ))}
    </div>
  )
}
