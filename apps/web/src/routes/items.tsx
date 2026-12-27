import { createFileRoute } from "@tanstack/react-router"
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
} from "@workspace/ui/components/select"
import { KindIcon, SpaceFilter } from "@/components"
import { ItemRowContent } from "@/components/item-row"
import { OptionSelect, type Option } from "@/components/pickers"
import { StatusBadge, statusLabels, statuses } from "@/components/status"
import { useAllItems } from "@/lib/api"
import type { BacklogItem } from "@/lib/api-types"

const itemStatuses = [...new Set([...statuses.project, ...statuses.task])]
type ItemStatus = (typeof itemStatuses)[number]
type Filters = {
  type?: BacklogItem["kind"]
  status?: ItemStatus[]
  goal?: string
  parent?: string
  space?: string
  label?: string
  pinned?: boolean
}

/** A ticket key such as G-1; anything else (an old numeric id) is dropped. */
function filterKey(value: unknown) {
  return typeof value === "string" && /^[A-Z]+-[1-9]\d*$/.test(value) ? value : undefined
}

function filterName(value: unknown) {
  return typeof value === "string" ? value.trim() || undefined : undefined
}

export const Route = createFileRoute("/items")({
  validateSearch: (search: Record<string, unknown>): Filters => {
    const status = Array.isArray(search.status) ? search.status : [search.status]
    const selected = itemStatuses.filter((option) => status.includes(option))
    return {
      type: search.type === "task" || search.type === "project" ? search.type : undefined,
      status: selected.length ? selected : undefined,
      goal: filterKey(search.goal),
      parent: filterKey(search.parent),
      space: filterName(search.space),
      label: filterName(search.label),
      pinned: search.type !== "project" && typeof search.pinned === "boolean" ? search.pinned : undefined,
    }
  },
  component: AllItemsPage,
})

function hasName(names: string[], filter: string) {
  return names.some((name) => name.toLowerCase() === filter.toLowerCase())
}

function matches(item: BacklogItem, filters: Filters) {
  const parent = item.breadcrumb.at(-1)
  return (
    (!filters.type || item.kind === filters.type) &&
    (!filters.status || filters.status.includes(item.status)) &&
    (filters.goal === undefined || item.breadcrumb.some((crumb) => crumb.kind === "goal" && crumb.key === filters.goal)) &&
    (filters.parent === undefined || (parent?.kind === "project" && parent.key === filters.parent)) &&
    (!filters.space || hasName(item.effective_spaces, filters.space)) &&
    (!filters.label || hasName(item.labels, filters.label)) &&
    (filters.pinned === undefined || (item.kind === "task" && item.pinned === filters.pinned))
  )
}

function hierarchyOptions(items: BacklogItem[], kind: "goal" | "project") {
  const options = new Map<string, Option>()
  for (const item of items) {
    const entity = item.kind === kind
      ? item
      : item.breadcrumb.find((crumb) => crumb.kind === kind)
    if (!entity || options.has(entity.key)) continue
    options.set(entity.key, {
      value: entity.key,
      label: `${entity.key} · ${entity.name}`,
      icon: <KindIcon kind={kind} />,
    })
  }
  return [...options.values()].sort((a, b) => a.label.localeCompare(b.label, undefined, { numeric: true }))
}

const any = " "

function FilterSelect({ label, all, value, options, onChange }: {
  label: string
  all: string
  value?: string
  options: Option[]
  onChange: (value?: string) => void
}) {
  const missing = value && !options.some((option) => option.value === value)
  return (
    <OptionSelect
      label={label}
      className="w-40 min-w-0"
      value={value ?? any}
      options={[
        { value: any, label: all },
        ...options,
        ...(missing ? [{ value, label: value }] : []),
      ]}
      onChange={(next) => onChange(next === any ? undefined : next)}
    />
  )
}

function AllItemsPage() {
  const filters = Route.useSearch()
  const navigate = Route.useNavigate()
  const query = useAllItems()
  const items = query.data ?? []
  const rows = items.filter((item) => matches(item, filters))
  const labels = [...new Set(items.flatMap((item) => item.labels))].sort((a, b) => a.localeCompare(b))
  const label = filters.label
  const selectedLabel = label ? labels.find((name) => hasName([name], label)) ?? label : undefined
  const selectedStatuses = filters.status ?? []
  const statusSummary = selectedStatuses.length === 1
    ? statusLabels[selectedStatuses[0]]
    : selectedStatuses.length ? `${selectedStatuses.length} statuses` : "All statuses"

  function update(patch: Partial<Filters>) {
    void navigate({
      resetScroll: false,
      viewTransition: false,
      search: (previous) => ({ ...previous, ...patch }),
    })
  }

  return (
    <div className="space-y-4">
      <header>
        <h1>All items</h1>
        {query.data && (
          <p role="status" className="text-sm text-muted-foreground">
            {rows.length} {rows.length === 1 ? "item" : "items"}
          </p>
        )}
      </header>
      <div
        role="group"
        aria-label="Item filters"
        className="grid grid-cols-2 gap-2 max-md:[&>button]:w-full md:flex md:flex-wrap"
      >
        <FilterSelect
          label="Type" all="All types" value={filters.type}
          options={[{ value: "task", label: "Tasks" }, { value: "project", label: "Projects" }]}
          onChange={(value) => update({
            type: value === "task" || value === "project" ? value : undefined,
            pinned: value === "project" ? undefined : filters.pinned,
          })}
        />
        <Select multiple value={selectedStatuses} onValueChange={(next) => {
          const status = itemStatuses.filter((option) => Array.isArray(next) && next.includes(option))
          update({ status: status.length ? status : undefined })
        }}>
          <SelectTrigger aria-label={`Status filter: ${statusSummary}`} className="w-40">
            {statusSummary}
          </SelectTrigger>
          <SelectContent>
            {itemStatuses.map((status) => (
              <SelectItem key={status} value={status} indicator="checkbox">
                <StatusBadge status={status} />
              </SelectItem>
            ))}
          </SelectContent>
        </Select>
        <FilterSelect
          label="Goal" all="All goals" value={filters.goal}
          options={hierarchyOptions(items, "goal")}
          onChange={(value) => update({ goal: filterKey(value) })}
        />
        <FilterSelect
          label="Parent project" all="All parent projects" value={filters.parent}
          options={hierarchyOptions(items, "project")}
          onChange={(value) => update({ parent: filterKey(value) })}
        />
        <SpaceFilter value={filters.space} onChange={(space) => update({ space })} />
        <FilterSelect
          label="Label" all="All labels" value={selectedLabel}
          options={labels.map((name) => ({ value: name, label: name }))}
          onChange={(label) => update({ label })}
        />
        {filters.type !== "project" && (
          <FilterSelect
            label="Task pin" all="Any pin state" value={filters.pinned?.toString()}
            options={[{ value: "true", label: "Pinned tasks" }, { value: "false", label: "Unpinned tasks" }]}
            onChange={(value) => update({ pinned: value === undefined ? undefined : value === "true" })}
          />
        )}
      </div>
      {query.isPending && <p role="status">Loading items…</p>}
      {query.error && <p role="alert">{query.error.message}</p>}
      {query.data && (rows.length ? (
        <ul className="border-b border-border">
          {rows.map((item) => (
            <li
              key={item.key}
              className="grid grid-cols-[minmax(0,1fr)_auto_auto] items-center gap-x-2 gap-y-1 border-t border-border px-3 py-2 text-sm md:grid-cols-[minmax(0,5fr)_minmax(0,4fr)_7rem_2rem] md:gap-x-3 md:py-1"
            >
              <ItemRowContent item={item} />
            </li>
          ))}
        </ul>
      ) : (
        <p className="text-sm text-muted-foreground">No matching items</p>
      ))}
    </div>
  )
}
