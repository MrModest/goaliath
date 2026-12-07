import { useRef, useState } from "react"
import { Markdown as TanStackMarkdown } from "@tanstack/markdown/react"
import { cn } from "@workspace/ui/lib/utils"

export function Markdown({
  children,
  className,
}: {
  children: string
  className?: string
}) {
  return (
    <div className={cn("markdown", className)}>
      <TanStackMarkdown frontmatter={false} headingIds={false}>
        {children}
      </TanStackMarkdown>
    </div>
  )
}

export function MarkdownEditor({
  value,
  onSave,
  placeholder = "Add a description",
  editLabel = "Edit Markdown",
  className,
}: {
  value: string
  onSave: (value: string) => void | Promise<unknown>
  placeholder?: string
  editLabel?: string
  className?: string
}) {
  const [draft, setDraft] = useState<string | null>(null)
  const [saving, setSaving] = useState(false)
  const [error, setError] = useState("")
  const inFlight = useRef(false)

  async function save() {
    if (draft === null || inFlight.current) return
    if (draft === value) {
      setDraft(null)
      setError("")
      return
    }
    inFlight.current = true
    setSaving(true)
    setError("")
    try {
      await onSave(draft)
      setDraft(null)
    } catch (error) {
      setError(error instanceof Error ? error.message : "Could not save")
    } finally {
      inFlight.current = false
      setSaving(false)
    }
  }

  return (
    <div className={cn("markdown-editor", className)}>
      {draft === null ? (
        <>
          {value && (
            <div
              onClick={(event) => {
                if (
                  !(event.target as Element).closest("a, input, button") &&
                  !window.getSelection()?.toString()
                )
                  setDraft(value)
              }}
            >
              <Markdown>{value}</Markdown>
            </div>
          )}
          <button
            type="button"
            className="text-action"
            onClick={() => setDraft(value)}
          >
            {value ? editLabel : placeholder}
          </button>
        </>
      ) : (
        <>
          <textarea
            className="field-control"
            autoFocus
            aria-label="Edit Markdown"
            rows={Math.max(3, draft.split("\n").length)}
            value={draft}
            readOnly={saving}
            onChange={(event) => setDraft(event.target.value)}
            onBlur={() => void save()}
            onKeyDown={(event) => {
              if (event.nativeEvent.isComposing) return
              if ((event.metaKey || event.ctrlKey) && event.key === "Enter") {
                event.preventDefault()
                void save()
              }
              if (event.key === "Escape" && !saving) {
                event.stopPropagation()
                setDraft(null)
                setError("")
              }
            }}
          />
          {error && (
            <p className="field-error" role="alert">
              {error}
            </p>
          )}
        </>
      )}
    </div>
  )
}
