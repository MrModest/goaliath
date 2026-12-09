import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react"
import { useDebouncedValue } from "@tanstack/react-pacer"
import { Plus, X } from "lucide-react"
import {
  Combobox,
  ComboboxChip,
  ComboboxChipRemove,
  ComboboxChips,
  ComboboxClear,
  ComboboxCollection,
  ComboboxContent,
  ComboboxEmpty,
  ComboboxGroup,
  ComboboxInput,
  ComboboxInputGroup,
  ComboboxItem,
  ComboboxLabel,
  ComboboxList,
  ComboboxTrigger,
} from "@workspace/ui/components/combobox"
import { cn } from "@workspace/ui/lib/utils"
import { useLabels } from "@/lib/api"

/** Same rules as the server: whitespace runs become "-", duplicates drop case-insensitively. */
export function normalizeLabel(label: string) {
  return label.trim().split(/\s+/).filter(Boolean).join("-")
}
const lower = (label: string) => label.toLowerCase()
const has = (labels: readonly string[], label: string) =>
  labels.some((existing) => lower(existing) === lower(label))

/** Jira-style label input: chips plus an async, searchable list; typing a new label offers to create it. */
export function LabelPicker({
  value,
  onChange,
  className,
  inlineEdit = false,
}: {
  value: string[]
  onChange: (labels: string[]) => void
  className?: string
  inlineEdit?: boolean
}) {
  const [editing, setEditing] = useState(false)
  const [open, setOpen] = useState(false)
  const [search, setSearch] = useState("")
  const viewButton = useRef<HTMLButtonElement>(null)
  const editor = useRef<HTMLDivElement>(null)
  const popup = useRef<HTMLDivElement>(null)
  const restoreFocus = useRef(false)
  const typed = normalizeLabel(search)
  const [query] = useDebouncedValue(typed, { wait: 150 })
  const labels = useLabels(query, open)

  // Filter locally too, so a stale page never answers Enter for the new text.
  const items = useMemo(() => {
    const names = (labels.data ?? [])
      .map(({ name }) => name)
      .filter((name) => !has(value, name) && lower(name).includes(lower(typed)))
    return typed && !has(names, typed) && !has(value, typed) ? [...names, typed] : names
  }, [labels.data, value, typed])
  const known = new Set(labels.data?.map(({ name }) => name))

  function finishEditing() {
    restoreFocus.current = true
    setOpen(false)
    setSearch("")
    setEditing(false)
  }

  useLayoutEffect(() => {
    if (!editing && restoreFocus.current) {
      restoreFocus.current = false
      viewButton.current?.focus()
    }
  }, [editing])

  useEffect(() => {
    if (!editing) return
    function onOutsideClick(event: MouseEvent) {
      if (!(event.target instanceof Node)) return
      if (editor.current?.contains(event.target) || popup.current?.contains(event.target)) return
      finishEditing()
    }
    document.addEventListener("click", onOutsideClick, true)
    return () => document.removeEventListener("click", onOutsideClick, true)
  }, [editing])

  if (inlineEdit && !editing) {
    return (
      <button
        ref={viewButton}
        type="button"
        className={cn("label-view", className)}
        aria-label={value.length ? `Edit labels: ${value.join(", ")}` : "Edit labels: None"}
        onClick={() => {
          setEditing(true)
          setOpen(true)
        }}
      >
        {value.length ? <LabelChips labels={value} max={Infinity} /> : "None"}
      </button>
    )
  }

  return (
    <Combobox<string, true>
      multiple
      items={items}
      filter={null}
      value={value}
      open={open}
      onOpenChange={setOpen}
      inputValue={search}
      onInputValueChange={setSearch}
      isItemEqualToValue={(a, b) => lower(a) === lower(b)}
      autoHighlight
      onValueChange={(next, { reason }) => {
        setSearch("")
        // Base UI clears every chip on Escape with the popup closed; Escape should only dismiss.
        if (reason === "escape-key") return
        const result: string[] = []
        for (const label of next.map(normalizeLabel))
          if (label && !has(result, label)) result.push(label)
        onChange(result)
      }}
    >
      <ComboboxInputGroup
        ref={editor}
        className={cn("ui-control label-input", className)}
        onKeyDownCapture={(event) => {
          if (!editing || open || event.key !== "Escape" || event.nativeEvent.isComposing) return
          event.preventDefault()
          event.stopPropagation()
          finishEditing()
        }}
      >
        <ComboboxChips className="flex min-w-0 flex-1 flex-wrap items-center gap-1" aria-label={value.length ? "Labels" : undefined}>
          {value.map((label) => (
            <ComboboxChip key={label} className="label-chip" aria-label={label}>
              {label}
              <ComboboxChipRemove className="label-chip-remove" aria-label={`Remove ${label}`}>
                <X size={12} />
              </ComboboxChipRemove>
            </ComboboxChip>
          ))}
          <ComboboxInput
            aria-label="Add label"
            autoFocus={editing}
            placeholder={value.length ? "" : "Add labels"}
            className="label-input-field"
          />
        </ComboboxChips>
        <ComboboxClear className="label-input-action" aria-label="Clear all labels" tabIndex={0}>
          <X size={14} />
        </ComboboxClear>
        <ComboboxTrigger className="label-input-action" aria-label="Toggle label suggestions" tabIndex={0} />
      </ComboboxInputGroup>
      <ComboboxContent ref={popup} className="w-[min(18rem,var(--available-width))]" aria-label="Labels">
        <ComboboxList>
          <ComboboxGroup>
            {!typed && <ComboboxLabel>All labels</ComboboxLabel>}
            <ComboboxCollection>
              {(item: string) => (
                <ComboboxItem key={item} value={item}>
                  {known.has(item) ? (
                    <span className="truncate">{item}</span>
                  ) : (
                    <>
                      <Plus size={14} className="text-muted-foreground" />
                      <span className="truncate">Create label "{item}"</span>
                    </>
                  )}
                </ComboboxItem>
              )}
            </ComboboxCollection>
          </ComboboxGroup>
        </ComboboxList>
        <ComboboxEmpty>
          {labels.isFetching || typed !== query
            ? "Searching…"
            : labels.error
              ? labels.error.message
              : "Type to create a label"}
        </ComboboxEmpty>
      </ComboboxContent>
    </Combobox>
  )
}

/** Compact read-only chips; past `max`, the rest collapse into "+N". */
export function LabelChips({ labels, max = 3, className }: { labels?: string[]; max?: number; className?: string }) {
  if (!labels?.length) return null
  const rest = labels.length - max
  return (
    <span className={cn("label-chips", className)} title={labels.join(", ")}>
      {labels.slice(0, rest > 0 ? max : undefined).map((label) => (
        <span key={label} className="label-tag">{label}</span>
      ))}
      {rest > 0 && <span className="label-tag">+{rest}</span>}
    </span>
  )
}
