import { useId, useMemo, useState } from "react"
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
import { useLinkTargets, useParents } from "@/lib/api"
import type { ItemKey as Key, ParentOption, TicketKind } from "@/lib/api-types"
import { ItemKey } from "./item-key"
import { KindIcon } from "./kind-icon"

/** What the trigger shows: a breadcrumb crumb or a picked option. */
export interface ParentChoice<K extends TicketKind = "goal" | "task"> {
  kind: K
  key: Key
  name: string
}

const plurals = { goal: "Goals", task: "Tasks", routine: "Routines" }
/** "goals, tasks and routines" */
const kindList = (kinds: readonly TicketKind[]) =>
  kinds
    .map((kind) => plurals[kind].toLowerCase())
    .join(", ")
    .replace(/, ([^,]*)$/, " and $1")

type Item = ParentOption | typeof none
const none = { kind: "none", key: "", realm: "", name: "No parent", path: "" } as const

export const crossRealmParent =
  "Choose a parent in this ticket's realm. Tickets can only be attached to a parent in the same realm."

const same = (a: { key: Key } | null, b: { key: Key } | null) => a?.key === b?.key

/** Searchable ticket picker grouped by kind (Goals / Tasks by default). */
export function ParentPicker<K extends TicketKind = "goal" | "task">({
  value,
  onChange,
  kinds = ["goal", "task"] as K[],
  allowNone = false,
  linkTargets = false,
  exclude,
  realm,
  disabled,
  label = "Parent",
  placeholder,
  className,
}: {
  value: ParentChoice<K> | null
  /** `key` is the picked ticket's key, null for "No parent". */
  onChange: (key: Key | null, choice: ParentChoice<K> | null) => void
  kinds?: readonly K[]
  allowNone?: boolean
  linkTargets?: boolean
  /** Leave out this ticket and everything under it. */
  exclude?: Key
  /** The ticket's realm: its tickets rank first, and other realms' show but can't be picked. */
  realm?: string
  disabled?: boolean
  label?: string
  /** What the trigger shows with nothing picked. */
  placeholder?: string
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
  const parents = useParents(query, { kinds: kinds.join(","), exclude, realm, enabled: open && !linkTargets })
  const targets = useLinkTargets(query, open && linkTargets)
  const results = linkTargets ? targets : parents
  const names = kindList(kinds)
  const noteId = useId()
  const otherRealms = Boolean(realm && results.data?.items.some((item) => item.realm !== realm))

  const groups = useMemo(() => {
    const items = results.data?.items ?? []
    return [
      { value: "", items: allowNone ? [none] : [] },
      ...kinds.map((kind) => ({
        value: plurals[kind],
        items: items.filter((item) => item.kind === kind) as Item[],
      })),
    ].filter((group) => group.items.length)
  }, [results.data, allowNone, kinds])

  const selected: Item | null = shown
    ? { ...shown, realm: realm ?? "", path: "" }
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
            : { kind: item.kind as K, key: item.key, name: item.name }
        setShown(choice)
        onChange(choice && choice.key, choice)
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
            {placeholder ?? (allowNone ? "No parent" : `Choose from ${names}`)}
          </span>
        )}
      </ComboboxTrigger>
      <ComboboxContent className="w-[min(22rem,var(--available-width))]" aria-label={label}>
        <ComboboxSearch placeholder={`Search ${names}, or a key like LIFE-2…`} aria-label={`Search ${names}`} />
        {otherRealms && (
          <p id={noteId} className="px-2 pt-1 pb-0.5 text-xs text-muted-foreground">
            {crossRealmParent}
          </p>
        )}
        <ComboboxEmpty>
          {results.isFetching || search.trim() !== query
            ? "Searching…"
            : results.error
              ? results.error.message
              : `No matching ${names}`}
        </ComboboxEmpty>
        <ComboboxList>
          {(group: (typeof groups)[number]) => (
            <ComboboxGroup key={group.value || "none"} items={group.items}>
              {group.value && <ComboboxLabel>{group.value}</ComboboxLabel>}
              <ComboboxCollection>
                {(item: Item) => {
                  const elsewhere = Boolean(realm && item.kind !== "none" && item.realm !== realm)
                  return (
                  <ComboboxItem
                    key={item.key || "none"}
                    value={item}
                    disabled={elsewhere}
                    title={elsewhere ? crossRealmParent : undefined}
                    aria-describedby={elsewhere ? noteId : undefined}
                    className={elsewhere ? "opacity-45" : undefined}
                  >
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
                  )
                }}
              </ComboboxCollection>
            </ComboboxGroup>
          )}
        </ComboboxList>
      </ComboboxContent>
    </Combobox>
  )
}
