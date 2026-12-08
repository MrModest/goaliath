import { useRef, useState, type ComponentPropsWithoutRef } from "react"
import { Markdown as TanStackMarkdown } from "@tanstack/markdown/react"
import { autolinksExtension } from "@tanstack/markdown/extensions/autolinks"
import { cn } from "@workspace/ui/lib/utils"
import { useMarkdownShortcuts } from "./markdown-shortcuts"

const extensions = [autolinksExtension()]

function Link({ href, children, title }: ComponentPropsWithoutRef<"a">) {
  const external = /^https?:\/\//i.test(href ?? "")
  return (
    <a
      href={href}
      title={title}
      {...(external && { target: "_blank", rel: "noopener noreferrer" })}
      onClick={(event) => event.stopPropagation()}
    >
      {children}
    </a>
  )
}

const components = { a: Link }

export function Markdown({
  children,
  className,
}: {
  children: string
  className?: string
}) {
  return (
    <div className={cn("markdown", className)}>
      <TanStackMarkdown
        frontmatter={false}
        headingIds={false}
        extensions={extensions}
        components={components}
      >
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
  const shortcuts = useMarkdownShortcuts()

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
            title={shortcuts.title}
            rows={Math.max(3, draft.split("\n").length)}
            value={draft}
            readOnly={saving}
            onChange={(event) => setDraft(event.target.value)}
            onBlur={() => {
              if (!shortcuts.linkOpen) void save()
            }}
            onPaste={shortcuts.onPaste}
            onKeyDown={(event) => {
              if (event.nativeEvent.isComposing) return
              shortcuts.onKeyDown(event)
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
          {shortcuts.popover}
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
