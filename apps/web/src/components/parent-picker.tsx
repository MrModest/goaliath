import { useMemo, useState } from "react"
import { useDebouncedValue } from "@tanstack/react-pacer"
import {
  Combobox,
  ComboboxCollection,
  ComboboxContent,
  ComboboxEmpty,
  ComboboxGroup,
  ComboboxItem,
  ComboboxLabel,
  ComboboxList,
  ComboboxSearch,
  ComboboxTrigger,
} from "@workspace/ui/components/combobox"
import { cn } from "@workspace/ui/lib/utils"
import { useParents } from "@/lib/api"
import type { GoalColor, Id, ParentOption, ParentRef } from "@/lib/api-types"
import { KindIcon } from "./kind-icon"

/** What the trigger shows: a breadcrumb crumb or a picked option. */
export interface ParentChoice {
  kind: "goal" | "project"
  id: Id
  name: string
  color?: GoalColor | null
}

type Item = ParentOption | typeof none
const none = { kind: "none", id: 0, name: "No parent", path: "", color: null } as const

const same = (a: { kind: string; id: Id } | null, b: { kind: string; id: Id } | null) =>
  a?.kind === b?.kind && a?.id === b?.id

/** Searchable async picker over GET /api/parents, grouped Goals / Projects. */
export function ParentPicker({
  value,
  onChange,
  allowNone = false,
  excludeProject,
  disabled,
  label = "Parent",
  className,
}: {
  value: ParentChoice | null
  onChange: (parent: ParentRef | null, choice: ParentChoice | null) => void
  allowNone?: boolean
  excludeProject?: Id
  disabled?: boolean
  label?: string
  className?: string
}) {
  // Show the pick at once; the server's breadcrumb takes over when it changes.
  const [shown, setShown] = useState(value)
  const [previous, setPrevious] = useState(value)
  if (!same(previous, value)) {
    setPrevious(value)
    setShown(value)
  }
  const [open, setOpen] = useState(false)
  const [search, setSearch] = useState("")
  const [query] = useDebouncedValue(search.trim(), { wait: 150 })
  const parents = useParents(query, { excludeProject, enabled: open })

  const groups = useMemo(() => {
    const items = parents.data?.items ?? []
    return [
      { value: "", items: allowNone ? [none] : [] },
      { value: "Goals", items: items.filter(({ kind }) => kind === "goal") },
      { value: "Projects", items: items.filter(({ kind }) => kind === "project") },
    ].filter((group) => group.items.length)
  }, [parents.data, allowNone])

  const selected: Item | null = shown
    ? { ...shown, color: shown.color ?? null, path: "" }
    : allowNone
      ? none
      : null

  return (
    <Combobox<Item>
      items={groups}
      filter={null}
      value={selected}
      open={open}
      onOpenChange={(next) => {
        setOpen(next)
        if (!next) setSearch("")
      }}
      inputValue={search}
      onInputValueChange={setSearch}
      itemToStringLabel={(item) => item.name}
      isItemEqualToValue={same}
      autoHighlight
      disabled={disabled}
      onValueChange={(item) => {
        if (!item || same(item, selected)) return
        const choice =
          item.kind === "none"
            ? null
            : { kind: item.kind, id: item.id, name: item.name, color: item.color }
        setShown(choice)
        onChange(choice && { kind: choice.kind, id: choice.id }, choice)
      }}
    >
      <ComboboxTrigger
        aria-label={`${label}: ${shown?.name ?? "none"}`}
        className={cn("w-full max-w-full", className)}
      >
        {shown ? (
          <>
            <KindIcon kind={shown.kind} color={shown.color ?? undefined} size={14} />
            <span className="truncate">{shown.name}</span>
          </>
        ) : (
          <span data-placeholder className="truncate">
            {allowNone ? "No parent" : "Choose a goal or project"}
          </span>
        )}
      </ComboboxTrigger>
      <ComboboxContent className="w-[min(22rem,var(--available-width))]" aria-label={label}>
        <ComboboxSearch placeholder="Search goals and projects…" aria-label="Search goals and projects" />
        <ComboboxEmpty>
          {parents.isFetching || search.trim() !== query
            ? "Searching…"
            : parents.error
              ? parents.error.message
              : "No matching goals or projects"}
        </ComboboxEmpty>
        <ComboboxList>
          {(group: (typeof groups)[number]) => (
            <ComboboxGroup key={group.value || "none"} items={group.items}>
              {group.value && <ComboboxLabel>{group.value}</ComboboxLabel>}
              <ComboboxCollection>
                {(item: Item) => (
                  <ComboboxItem key={`${item.kind}:${item.id}`} value={item}>
                    {item.kind === "none" ? (
                      <span className="text-muted-foreground">No parent</span>
                    ) : (
                      <>
                        <KindIcon kind={item.kind} color={item.color ?? undefined} size={14} />
                        <span className="max-w-[65%] min-w-0 truncate">{item.name}</span>
                        {item.path && (
                          <span className="ml-auto min-w-0 truncate pl-2 text-xs text-muted-foreground">
                            {item.path}
                          </span>
                        )}
                      </>
                    )}
                  </ComboboxItem>
                )}
              </ComboboxCollection>
            </ComboboxGroup>
          )}
        </ComboboxList>
      </ComboboxContent>
    </Combobox>
  )
}
