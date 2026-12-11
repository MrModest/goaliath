import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react"
import { useDebouncedValue } from "@tanstack/react-pacer"
import { Boxes, Plus, X } from "lucide-react"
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
import { OptionSelect } from "./pickers"
import type { InheritedSpace } from "@/lib/api-types"

/** Same rules as the server: whitespace runs become "-", duplicates drop case-insensitively. */
export function normalizeLabel(label: string) {
  return label.trim().split(/\s+/).filter(Boolean).join("-")
}
const lower = (label: string) => label.toLowerCase()
const has = (labels: readonly string[], label: string) =>
  labels.some((existing) => lower(existing) === lower(label))

/**
 * Jira-style label input: chips plus an async, searchable list; typing a new label offers to create it.
 * With `kind="space"` it edits spaces instead, and shows `inherited` spaces as muted chips that can't be removed.
 */
export function LabelPicker({
  value,
  onChange,
  className,
  inlineEdit = false,
  kind = "label",
  inherited = [],
}: {
  value: string[]
  onChange: (labels: string[]) => void
  className?: string
  inlineEdit?: boolean
  kind?: "label" | "space"
  inherited?: InheritedSpace[]
}) {
  const nouns = `${kind}s`
  const Nouns = kind === "space" ? "Spaces" : "Labels"
  const chipClass = kind === "space" ? "label-chip space-chip" : "label-chip"
  const inheritedNames = inherited.map(({ name }) => name)
  const [editing, setEditing] = useState(false)
  const [open, setOpen] = useState(false)
  const [search, setSearch] = useState("")
  const viewButton = useRef<HTMLButtonElement>(null)
  const editor = useRef<HTMLDivElement>(null)
  const popup = useRef<HTMLDivElement>(null)
  const restoreFocus = useRef(false)
  const typed = normalizeLabel(search)
  const [query] = useDebouncedValue(typed, { wait: 150 })
  const labels = useLabels(query, open, `/${nouns}`)

  // Filter locally too, so a stale page never answers Enter for the new text.
  const items = useMemo(() => {
    const names = (labels.data ?? [])
      .map(({ name }) => name)
      .filter((name) => !has(value, name) && !inherited.some((space) => lower(space.name) === lower(name)) && lower(name).includes(lower(typed)))
    const taken = has(names, typed) || has(value, typed) || inherited.some((space) => lower(space.name) === lower(typed))
    return typed && !taken ? [...names, typed] : names
  }, [labels.data, value, typed, inherited])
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
        aria-label={
          value.length || inherited.length
            ? `Edit ${nouns}: ${[...inheritedNames, ...value].join(", ")}`
            : `Edit ${nouns}: None`
        }
        onClick={() => {
          setEditing(true)
          setOpen(true)
        }}
      >
        {value.length || inherited.length ? (
          <span className="label-chips">
            <InheritedChips inherited={inherited} className="label-tag space-tag" />
            <LabelChips labels={value} max={Infinity} space={kind === "space"} />
          </span>
        ) : (
          "None"
        )}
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
        <ComboboxChips className="flex min-w-0 flex-1 flex-wrap items-center gap-1" aria-label={value.length ? Nouns : undefined}>
          <InheritedChips inherited={inherited} className={chipClass} />
          {value.map((label) => (
            <ComboboxChip key={label} className={chipClass} aria-label={label}>
              {label}
              <ComboboxChipRemove className="label-chip-remove" aria-label={`Remove ${label}`}>
                <X size={12} />
              </ComboboxChipRemove>
            </ComboboxChip>
          ))}
          <ComboboxInput
            aria-label={`Add ${kind}`}
            autoFocus={editing}
            placeholder={value.length ? "" : `Add ${nouns}`}
            className="label-input-field"
          />
        </ComboboxChips>
        <ComboboxClear className="label-input-action" aria-label={`Clear all ${nouns}`} tabIndex={0}>
          <X size={14} />
        </ComboboxClear>
        <ComboboxTrigger className="label-input-action" aria-label={`Toggle ${kind} suggestions`} tabIndex={0} />
      </ComboboxInputGroup>
      <ComboboxContent ref={popup} className="w-[min(18rem,var(--available-width))]" aria-label={Nouns}>
        <ComboboxList>
          <ComboboxGroup>
            {!typed && <ComboboxLabel>All {nouns}</ComboboxLabel>}
            <ComboboxCollection>
              {(item: string) => (
                <ComboboxItem key={item} value={item}>
                  {known.has(item) ? (
                    <span className="truncate">{item}</span>
                  ) : (
                    <>
                      <Plus size={14} className="text-muted-foreground" />
                      <span className="truncate">Create {kind} "{item}"</span>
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
              : `Type to create a ${kind}`}
        </ComboboxEmpty>
      </ComboboxContent>
    </Combobox>
  )
}

/** Inherited spaces: muted, not removable, titled with the ancestor that sets them. */
function InheritedChips({ inherited, className }: { inherited: InheritedSpace[]; className: string }) {
  return inherited.map(({ name, from }) => (
    <span
      key={name}
      className={cn(className, "space-inherited")}
      title={`Inherited from ${from.name}`}
      aria-label={`${name}, inherited from ${from.name}`}
    >
      {name}
    </span>
  ))
}

/** Compact read-only chips; past `max`, the rest collapse into "+N". `space` styles them as spaces. */
export function LabelChips({
  labels,
  max = 3,
  className,
  space = false,
}: {
  labels?: string[]
  max?: number
  className?: string
  space?: boolean
}) {
  if (!labels?.length) return null
  const rest = labels.length - max
  const tag = space ? "label-tag space-tag" : "label-tag"
  return (
    <span className={cn("label-chips", className)} title={`${space ? "Spaces: " : ""}${labels.join(", ")}`}>
      {labels.slice(0, rest > 0 ? max : undefined).map((label) => (
        <span key={label} className={tag}>{label}</span>
      ))}
      {rest > 0 && <span className={tag}>+{rest}</span>}
    </span>
  )
}

/** Effective spaces on cards and rows: a small icon, then compact chips with "+N" overflow. */
export function SpaceChips({ spaces, max = 2, className }: { spaces?: string[]; max?: number; className?: string }) {
  if (!spaces?.length) return null
  return (
    <span className={cn("space-chips", className)}>
      <Boxes size={12} aria-label="Spaces" className="space-icon" />
      <LabelChips labels={spaces} max={max} space />
    </span>
  )
}

/** " " can't be a space name (names have no whitespace), so it stands for "All spaces". */
const allSpaces = " "

/** Single-select toolbar filter over the spaces in use; `undefined` means all spaces. */
export function SpaceFilter({ value, onChange }: { value?: string; onChange: (space?: string) => void }) {
  const spaces = useLabels("", true, "/spaces")
  const names = spaces.data?.map(({ name }) => name) ?? []
  if (value && !has(names, value)) names.push(value)
  return (
    <OptionSelect
      label="Space"
      value={value ?? allSpaces}
      onChange={(next) => onChange(next === allSpaces ? undefined : next)}
      options={[
        { value: allSpaces, label: "All spaces", icon: <Boxes size={14} aria-hidden="true" /> },
        ...names.map((name) => ({ value: name, label: name, icon: <Boxes size={14} aria-hidden="true" /> })),
      ]}
      className="min-w-0 max-md:flex-1 md:w-40"
    />
  )
}
