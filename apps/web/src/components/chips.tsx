import { Pin } from "lucide-react"
import type { DateStr, Environment } from "@/lib/api-types"
import { pop } from "@/lib/motion"
import { EnvironmentIcon } from "./environment-icon"

const dueFormat = new Intl.DateTimeFormat(undefined, {
  month: "short",
  day: "numeric",
  timeZone: "UTC",
})

export function DueChip({
  due,
  today,
}: {
  due: DateStr | null
  today: DateStr
}) {
  if (!due) return null
  const state = due < today ? "overdue" : due === today ? "today" : "future"
  return (
    <time className="meta-chip due-chip" dateTime={due} data-state={state}>
      {state === "today" ? "today" : dueFormat.format(new Date(due))}
    </time>
  )
}

export function EnvChip({
  environment,
  showName = false,
}: {
  environment?: Environment | null
  showName?: boolean
}) {
  if (!environment) return null
  return (
    <span className="meta-chip" title={environment.name}>
      <span
        role={showName ? undefined : "img"}
        aria-label={showName ? undefined : environment.name}
        aria-hidden={showName || undefined}
      >
        <EnvironmentIcon icon={environment.icon} color={environment.color} />
      </span>
      {showName && <span>{environment.name}</span>}
    </span>
  )
}

export function PinButton({
  pinned,
  pinAgeDays,
  onChange,
  disabled,
}: {
  pinned: boolean
  pinAgeDays?: number | null
  onChange: (pinned: boolean) => void
  disabled?: boolean
}) {
  return (
    <button
      type="button"
      className="pin-button"
      aria-label={pinned ? "Unpin" : "Pin"}
      aria-pressed={pinned}
      data-old={pinned && (pinAgeDays ?? 0) > 10}
      disabled={disabled}
      onClick={(event) => {
        pop(event.currentTarget.querySelector("svg"), "rotate(-20deg) scale(1.2)")
        onChange(!pinned)
      }}
    >
      {pinned && pinAgeDays != null && (
        <span>{pinAgeDays === 0 ? "new" : `${pinAgeDays}d`}</span>
      )}
      <Pin
        size={14}
        fill={pinned ? "currentColor" : "none"}
        aria-hidden="true"
      />
    </button>
  )
}

export function StepPreview({
  step,
  today,
  environments,
}: {
  step: { due: DateStr | null; environment_ids: number[] }
  today: DateStr
  environments: readonly Environment[]
}) {
  if (!step.due && !step.environment_ids.length) return null
  return (
    <div className="step-preview">
      <DueChip due={step.due} today={today} />
      {environments
        .filter(({ id }) => step.environment_ids.includes(id))
        .map((environment) => (
          <EnvChip key={environment.id} environment={environment} showName />
        ))}
    </div>
  )
}
