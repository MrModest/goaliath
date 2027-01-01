import { createFileRoute } from "@tanstack/react-router"
import { ChevronDown, ChevronRight } from "lucide-react"
import { useState } from "react"
import { Button } from "@workspace/ui/components/button"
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
import { buildItemsTree, type ItemNode } from "@/lib/items-tree"
import { usePersistedFlag } from "@/lib/persisted-flag"

const itemStatuses = statuses.task
type ItemStatus = (typeof itemStatuses)[number]
type Filters = {
  status?: ItemStatus[]
  goal?: string
  parent?: string
  space?: string
  label?: string
  pinned?: boolean
}

/** A ticket key such as LIFE-1; anything else (an old numeric id) is dropped. */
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
      status: selected.length ? selected : undefined,
      goal: filterKey(search.goal),
      parent: filterKey(search.parent),
      space: filterName(search.space),
      label: filterName(search.label),
      pinned: typeof search.pinned === "boolean" ? search.pinned : undefined,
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
    (!filters.status || filters.status.includes(item.status)) &&
    (filters.goal === undefined || item.breadcrumb.some((crumb) => crumb.kind === "goal" && crumb.key === filters.goal)) &&
    (filters.parent === undefined || (parent?.kind === "task" && parent.key === filters.parent)) &&
    (!filters.space || hasName(item.effective_spaces, filters.space)) &&
    (!filters.label || hasName(item.labels, filters.label)) &&
    (filters.pinned === undefined || item.pinned === filters.pinned)
  )
}

/** Goals above any item, or the tasks that are some item's direct parent. */
function hierarchyOptions(items: BacklogItem[], kind: "goal" | "task") {
  const options = new Map<string, Option>()
  for (const item of items) {
    const entity = kind === "goal"
      ? item.breadcrumb.find((crumb) => crumb.kind === kind)
      : item.breadcrumb.at(-1)
    if (entity?.kind !== kind) continue
    if (options.has(entity.key)) continue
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

const rowClass = "grid grid-cols-[minmax(0,1fr)_auto_auto] items-center gap-x-2 gap-y-1 border-t border-border py-2 pr-3 text-sm md:grid-cols-[minmax(0,5fr)_minmax(0,3fr)_7rem_2.75rem] md:gap-x-3 md:py-1 md:[&>:last-child]:justify-self-end"

function ItemTreeRow({ node, depth }: { node: ItemNode; depth: number }) {
  const [open, setOpen] = useState(true)
  const { item, children } = node
  const hasChildren = children.length > 0
  const indent = { marginInlineStart: `min(${depth * 22}px, 20vw)` }
  return (
    <li>
      <div className={node.matches ? rowClass : `${rowClass} text-muted-foreground`}>
        <ItemRowContent
          item={item}
          hideBreadcrumb={depth > 0}
          hideChips
          leading={(
            <>
              {!node.matches && <span className="sr-only">Parent of a matching task</span>}
              {hasChildren ? (
                <button
                  type="button"
                  className="tree-toggle"
                  style={indent}
                  aria-expanded={open}
                  aria-label={`${open ? "Collapse" : "Expand"} ${item.name}`}
                  onClick={() => setOpen(!open)}
                >
                  {open ? <ChevronDown size={14} aria-hidden="true" /> : <ChevronRight size={14} aria-hidden="true" />}
                </button>
              ) : <span className="w-5 shrink-0" style={indent} />}
            </>
          )}
        />
      </div>
      {hasChildren && (
        <ul role="list" hidden={!open}>
          {children.map((child) => <ItemTreeRow key={child.item.key} node={child} depth={depth + 1} />)}
        </ul>
      )}
    </li>
  )
}

function AllItemsPage() {
  const filters = Route.useSearch()
  const navigate = Route.useNavigate()
  const query = useAllItems()
  const [tree, setTree] = usePersistedFlag("goaliath.items-tree")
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
      <header className="flex items-start justify-between gap-2">
        <div>
          <h1>All items</h1>
          {query.data && (
            <p role="status" className="text-sm text-muted-foreground">
              {rows.length} {rows.length === 1 ? "item" : "items"}
            </p>
          )}
        </div>
        <Button
          type="button"
          size="lg"
          variant="outline"
          className="aria-pressed:border-primary/40 aria-pressed:text-primary"
          aria-pressed={tree}
          onClick={() => setTree(!tree)}
        >
          Tree view
        </Button>
      </header>
      <div
        role="group"
        aria-label="Item filters"
        className="grid grid-cols-2 gap-2 max-md:[&>button]:w-full md:flex md:flex-wrap"
      >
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
          label="Parent task" all="All parent tasks" value={filters.parent}
          options={hierarchyOptions(items, "task")}
          onChange={(value) => update({ parent: filterKey(value) })}
        />
        <SpaceFilter value={filters.space} onChange={(space) => update({ space })} />
        <FilterSelect
          label="Label" all="All labels" value={selectedLabel}
          options={labels.map((name) => ({ value: name, label: name }))}
          onChange={(label) => update({ label })}
        />
        <FilterSelect
          label="Task pin" all="Any pin state" value={filters.pinned?.toString()}
          options={[{ value: "true", label: "Pinned tasks" }, { value: "false", label: "Unpinned tasks" }]}
          onChange={(value) => update({ pinned: value === undefined ? undefined : value === "true" })}
        />
      </div>
      {query.isPending && <p role="status">Loading items…</p>}
      {query.error && <p role="alert">{query.error.message}</p>}
      {query.data && (rows.length ? (
        <ul role={tree ? "list" : undefined} className="border-b border-border">
          {tree ? buildItemsTree(items, rows).map((node) => (
            <ItemTreeRow key={node.item.key} node={node} depth={0} />
          )) : rows.map((item) => (
            <li key={item.key} className={`${rowClass} pl-3`}>
              <ItemRowContent item={item} hideChips />
            </li>
          ))}
        </ul>
      ) : (
        <p className="text-sm text-muted-foreground">No matching items</p>
      ))}
    </div>
  )
}
