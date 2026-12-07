import { useState, type Ref } from "react"
import { Button } from "@workspace/ui/components/button"
import {
  useCreateEnvironment,
  useDeleteEnvironment,
  useUpdateEnvironment,
} from "@/lib/api"
import type { Environment } from "@/lib/api-types"
import { EnvironmentIconField } from "./environment-icon"

export function EnvironmentEditor({
  dialog,
  environments,
}: {
  dialog: Ref<HTMLDialogElement>
  environments: Environment[]
}) {
  const create = useCreateEnvironment()
  return (
    <dialog
      ref={dialog}
      className="new-step-dialog"
      aria-labelledby="edit-environments-title"
    >
      <div className="dialog-heading">
        <h2 id="edit-environments-title">Edit task environments</h2>
        <form method="dialog">
          <Button type="submit" variant="ghost" size="sm">
            Close
          </Button>
        </form>
      </div>
      <div className="mt-4 grid gap-3">
        {environments.map((environment) => (
          <EnvironmentRow
            key={JSON.stringify([
              environment.id,
              environment.name,
              environment.emoji,
            ])}
            environment={environment}
          />
        ))}
        <EnvironmentForm label="Add" mutation={create} />
      </div>
    </dialog>
  )
}

function EnvironmentRow({ environment }: { environment: Environment }) {
  const update = useUpdateEnvironment(environment.id)
  const remove = useDeleteEnvironment(environment.id)

  return (
    <EnvironmentForm
      environment={environment}
      label="Save"
      mutation={update}
      removing={remove.isPending}
    >
      <Button
        type="button"
        size="sm"
        variant="ghost"
        aria-label={`Delete ${environment.name}`}
        disabled={update.isPending || remove.isPending}
        onClick={() => {
          if (
            window.confirm(
              `Delete “${environment.name}”? Its steps will be kept and their environment cleared.`
            )
          )
            remove.mutate()
        }}
      >
        Delete
      </Button>
      {remove.error && (
        <p className="field-error col-span-full" role="alert">
          {remove.error.message}
        </p>
      )}
    </EnvironmentForm>
  )
}

function EnvironmentForm({
  label,
  mutation,
  environment,
  removing,
  children,
}: {
  label: string
  mutation:
    | ReturnType<typeof useCreateEnvironment>
    | ReturnType<typeof useUpdateEnvironment>
  environment?: Environment
  removing?: boolean
  children?: React.ReactNode
}) {
  const [selectedEmoji, setSelectedEmoji] = useState<string>()
  const busy = mutation.isPending || removing
  return (
    <form
      className="grid grid-cols-[minmax(0,7rem)_minmax(0,1fr)_auto_auto] items-center gap-2"
      aria-label={environment ? `Edit ${environment.name}` : "Add environment"}
      onSubmit={async (event) => {
        event.preventDefault()
        const form = event.currentTarget
        const fields = new FormData(form)
        const emoji = String(fields.get("emoji")).trim()
        const name = String(fields.get("name")).trim()
        if (busy || !emoji || !name) return
        try {
          await mutation.mutateAsync({ name, emoji })
          if (!environment) {
            form.reset()
            setSelectedEmoji(undefined)
          }
        } catch {
          // The mutation error is shown below the inputs.
        }
      }}
    >
      <EnvironmentIconField
        savedEmoji={environment?.emoji}
        selectedEmoji={selectedEmoji}
        onChange={setSelectedEmoji}
        disabled={!!busy}
      />
      <input
        name="name"
        aria-label="Name"
        placeholder="Name"
        className="field-control min-w-0"
        defaultValue={environment?.name}
        required
        disabled={busy}
      />
      <Button type="submit" size="sm" variant="outline" disabled={busy}>
        {label}
      </Button>
      {children}
      {mutation.error && (
        <p className="field-error col-span-full" role="alert">
          {mutation.error.message}
        </p>
      )}
    </form>
  )
}
