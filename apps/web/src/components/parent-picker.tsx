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
import type { Id, LinkableKind, ParentOption } from "@/lib/api-types"
import { ItemKey } from "./item-key"
import { KindIcon } from "./kind-icon"

/** What the trigger shows: a breadcrumb crumb or a picked option. */
export interface ParentChoice<K extends LinkableKind = "goal" | "project"> {
  kind: K
  id: Id
  name: string
}

const plurals = { goal: "Goals", project: "Projects", task: "Tasks" }
/** "goals, projects and tasks" */
const kindList = (kinds: readonly LinkableKind[]) =>
  kinds
    .map((kind) => plurals[kind].toLowerCase())
    .join(", ")
    .replace(/, ([^,]*)$/, " and $1")

type Item = ParentOption | typeof none
const none = { kind: "none", id: 0, name: "No parent", path: "", color: null } as const

const same = (a: { kind: string; id: Id } | null, b: { kind: string; id: Id } | null) =>
  a?.kind === b?.kind && a?.id === b?.id

/** Searchable async picker over GET /api/parents, grouped by kind (Goals / Projects by default). */
export function ParentPicker<K extends LinkableKind = "goal" | "project">({
  value,
  onChange,
  kinds = ["goal", "project"] as K[],
  allowNone = false,
  excludeProject,
  disabled,
  label = "Parent",
  className,
}: {
  value: ParentChoice<K> | null
  onChange: (parent: { kind: K; id: Id } | null, choice: ParentChoice<K> | null) => void
  kinds?: readonly K[]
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
  const parents = useParents(query, { kinds: kinds.join(","), excludeProject, enabled: open })
  const names = kindList(kinds)

  const groups = useMemo(() => {
    const items = parents.data?.items ?? []
    return [
      { value: "", items: allowNone ? [none] : [] },
      ...kinds.map((kind) => ({
        value: plurals[kind],
        items: items.filter((item) => item.kind === kind) as Item[],
      })),
    ].filter((group) => group.items.length)
  }, [parents.data, allowNone, kinds])

  const selected: Item | null = shown
    ? { ...shown, key: "", color: null, path: "" }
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
            : { kind: item.kind as K, id: item.id, name: item.name }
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
            <KindIcon kind={shown.kind} size={14} />
            <span className="truncate">{shown.name}</span>
          </>
        ) : (
          <span data-placeholder className="truncate">
            {allowNone ? "No parent" : `Choose from ${names}`}
          </span>
        )}
      </ComboboxTrigger>
      <ComboboxContent className="w-[min(22rem,var(--available-width))]" aria-label={label}>
        <ComboboxSearch placeholder={`Search ${names}, or a key like P-2…`} aria-label={`Search ${names}`} />
        <ComboboxEmpty>
          {parents.isFetching || search.trim() !== query
            ? "Searching…"
            : parents.error
              ? parents.error.message
              : `No matching ${names}`}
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
                        <KindIcon kind={item.kind} size={14} />
                        <ItemKey value={item.key} />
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
