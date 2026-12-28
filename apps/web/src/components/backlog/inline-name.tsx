import { useState, type ReactNode } from "react"
import { Button } from "@workspace/ui/components/button"

export function InlineName({
  label,
  value = "",
  submitLabel,
  onSave,
  onClose,
  children,
}: {
  label: string
  value?: string
  submitLabel: string
  /** Gets the form's other fields too, such as `children`'s inputs. */
  onSave: (name: string, fields: FormData) => Promise<unknown>
  onClose: () => void
  /** More fields, shown after the name. */
  children?: ReactNode
}) {
  const [name, setName] = useState(value)
  const [saving, setSaving] = useState(false)
  const [error, setError] = useState("")

  return (
    <form
      className="flex flex-wrap items-center gap-2"
      onSubmit={async (event) => {
        event.preventDefault()
        if (!name.trim() || saving) return
        setSaving(true)
        setError("")
        try {
          await onSave(name.trim(), new FormData(event.currentTarget))
          onClose()
        } catch (error) {
          setError(error instanceof Error ? error.message : "Could not save")
          setSaving(false)
        }
      }}
    >
      <input
        autoFocus
        aria-label={label}
        placeholder={label}
        value={name}
        disabled={saving}
        onChange={(event) => setName(event.target.value)}
        onKeyDown={(event) => {
          if (event.key === "Escape" && !saving) onClose()
        }}
        className="min-w-0 flex-1 rounded-md border border-border bg-background px-2 py-1 text-sm"
      />
      {children}
      <Button size="sm" type="submit" disabled={!name.trim() || saving}>
        {submitLabel}
      </Button>
      <Button
        size="sm"
        type="button"
        variant="ghost"
        disabled={saving}
        onClick={onClose}
      >
        Cancel
      </Button>
      {error && (
        <p role="alert" className="w-full text-sm text-destructive">
          {error}
        </p>
      )}
    </form>
  )
}
