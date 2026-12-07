import { useGoals, useProjects } from "@/lib/api"
import type { ParentRef } from "@/lib/api-types"

function parentKey(parent: ParentRef) {
  return `${parent.kind}:${parent.id}`
}

export function ParentSelect({
  value,
  onChange,
  optional = false,
  disabled,
  label = "Belongs to",
}: {
  value: ParentRef | null
  onChange: (parent: ParentRef | null) => void
  optional?: boolean
  disabled?: boolean
  label?: string
}) {
  const goals = useGoals()
  const projects = useProjects()
  const goalOptions = goals.data?.groups.flatMap((group) => group.goals) ?? []
  const projectOptions = projects.data ?? []
  const loading = goals.isPending || projects.isPending
  const error = goals.error ?? projects.error

  return (
    <span className="block max-w-full min-w-0">
      <select
        aria-label={label}
        className="field-control max-w-full"
        value={value ? parentKey(value) : ""}
        disabled={disabled || loading || Boolean(error)}
        required={!optional}
        onChange={(event) => {
          const [kind, id] = event.currentTarget.value.split(":")
          onChange(
            kind === "goal" || kind === "project"
              ? { kind, id: Number(id) }
              : null
          )
        }}
      >
        <option value="" disabled={!optional}>
          {optional ? "None" : "Choose a goal or project"}
        </option>
        {value &&
          (value.kind === "goal" ? goalOptions : projectOptions).every(
            ({ id }) => id !== value.id
          ) && (
            <option value={parentKey(value)}>
              {loading ? "Loading…" : "Current parent"}
            </option>
          )}
        <optgroup label="Goals">
          {goalOptions.map((goal) => (
            <option key={goal.id} value={`goal:${goal.id}`}>
              {goal.name}
            </option>
          ))}
        </optgroup>
        <optgroup label="Projects">
          {projectOptions.map((project) => (
            <option key={project.id} value={`project:${project.id}`}>
              {[
                ...project.breadcrumb.map(({ name }) => name),
                project.name,
              ].join(" › ")}
            </option>
          ))}
        </optgroup>
      </select>
      {error && (
        <span className="field-error" role="alert">
          {error.message}
        </span>
      )}
    </span>
  )
}
