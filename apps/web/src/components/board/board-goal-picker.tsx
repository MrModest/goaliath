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
import type { Id, ParentOption } from "@/lib/api-types"

type GoalOption = Pick<ParentOption, "id" | "name">

export function BoardGoalPicker({
  ids,
  onChange,
}: {
  ids: Id[]
  onChange: (ids: Id[]) => void
}) {
  const [open, setOpen] = useState(false)
  const [search, setSearch] = useState("")
  const [query] = useDebouncedValue(search.trim(), { wait: 150 })
  const { data, isFetching, error } = useParents(query, {
    kinds: "goal",
    enabled: open,
  })
  const goals = useGoals(ids.length === 1)
  const items = data?.items ?? []
  const selected = ids.map(
    (id) =>
      items.find((item) => item.id === id) ??
      goals.data?.groups
        .flatMap((group) => group.goals)
        .find((goal) => goal.id === id) ?? { id, name: `Goal ${id}` }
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
      onValueChange={(values) => onChange(values.map(({ id }) => id))}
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
      isItemEqualToValue={(item, value) => item.id === value.id}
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
            <ComboboxItem key={item.id} value={item} indicator="checkbox">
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
            disabled={!ids.length}
            onClick={() => onChange([])}
          >
            Clear
          </Button>
        </div>
      </ComboboxContent>
    </Combobox>
  )
}
