import { useState } from "react"
import { useDebouncedValue } from "@tanstack/react-pacer"
import { Button } from "@workspace/ui/components/button"
import {
  Combobox,
  ComboboxContent,
  ComboboxEmpty,
  ComboboxItem,
  ComboboxList,
  ComboboxSearch,
  ComboboxTrigger,
} from "@workspace/ui/components/combobox"
import { KindIcon } from "@/components/kind-icon"
import { useGoals, useParents } from "@/lib/api"
import type { ItemKey, ParentOption } from "@/lib/api-types"

type GoalOption = Pick<ParentOption, "key" | "name">

export function BoardGoalPicker({
  keys,
  onChange,
}: {
  keys: ItemKey[]
  onChange: (keys: ItemKey[]) => void
}) {
  const [open, setOpen] = useState(false)
  const [search, setSearch] = useState("")
  const [query] = useDebouncedValue(search.trim(), { wait: 150 })
  const { data, isFetching, error } = useParents(query, {
    kinds: "goal",
    enabled: open,
  })
  const goals = useGoals(keys.length === 1)
  const items = data?.items ?? []
  const selected = keys.map(
    (key) =>
      items.find((item) => item.key === key) ??
      goals.data?.groups
        .flatMap((group) => group.goals)
        .find((goal) => goal.key === key) ?? { key, name: key }
  )
  const label =
    selected.length === 0
      ? "All goals"
      : selected.length === 1
        ? selected[0].name
        : `${selected.length} goals`

  return (
    <Combobox<GoalOption, true>
      multiple
      value={selected}
      onValueChange={(values) => onChange(values.map(({ key }) => key))}
      items={items}
      filter={null}
      open={open}
      onOpenChange={(next) => {
        setOpen(next)
        if (!next) setSearch("")
      }}
      inputValue={search}
      onInputValueChange={(value, details) => {
        if (!details.isItemPress) setSearch(value)
      }}
      isItemEqualToValue={(item, value) => item.key === value.key}
      itemToStringLabel={(item) => item.name}
      autoHighlight
    >
      <ComboboxTrigger
        aria-label={`Filter by goals: ${label}`}
        className="min-w-0 flex-1 md:w-52 md:flex-none"
      >
        <KindIcon kind="goal" size={14} />
        <span className="truncate">{label}</span>
      </ComboboxTrigger>
      <ComboboxContent
        className="w-[min(22rem,var(--available-width))]"
        aria-label="Filter by goals"
        align="end"
      >
        <ComboboxSearch placeholder="Search goals…" aria-label="Search goals" />
        <ComboboxEmpty>
          {isFetching || search.trim() !== query
            ? "Searching…"
            : (error?.message ?? "No matching goals")}
        </ComboboxEmpty>
        <ComboboxList>
          {(item: GoalOption) => (
            <ComboboxItem key={item.key} value={item} indicator="checkbox">
              <KindIcon kind="goal" size={14} />
              <span className="min-w-0 truncate">{item.name}</span>
            </ComboboxItem>
          )}
        </ComboboxList>
        <div className="flex justify-end border-t border-border p-2">
          <Button
            type="button"
            size="sm"
            variant="ghost"
            disabled={!keys.length}
            onClick={() => onChange([])}
          >
            Clear
          </Button>
        </div>
      </ComboboxContent>
    </Combobox>
  )
}
