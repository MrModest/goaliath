import { useState, type ReactNode } from "react"
import { Link } from "@tanstack/react-router"
import { ChevronDown, ChevronRight, GripVertical, Plus } from "lucide-react"
import { closestCenter, type CollisionDetection, DndContext, DragOverlay, type DragMoveEvent, type KeyboardCoordinateGetter, KeyboardSensor, PointerSensor, useSensor, useSensors } from "@dnd-kit/core"
import { arrayMove, SortableContext, sortableKeyboardCoordinates, useSortable, verticalListSortingStrategy } from "@dnd-kit/sortable"
import { Button } from "@workspace/ui/components/button"
import { Breadcrumb, Comments, ItemKey, KindIcon, MarkdownEditor, PinButton, ProgressBar, StatusSelect } from "@/components"
import { OptionSelect } from "@/components/pickers"
import { useCreateProject, useCreateRoutine, useCreateTask, useReorderChildren, useUpdateProject, useUpdateRoutine, useUpdateTask } from "@/lib/api"
import { DropLine, finalIndex, sortableEdge, type Edge } from "@/components/drag"
import type { Breadcrumb as Crumbs, GoalColor, ParentRef, TreeNode } from "@/lib/api-types"
import { PanelEdge } from "@/components/panel-edge"
import { usePersistedFlag } from "@/lib/persisted-flag"
import { DeleteMenu, type DetailDeletion } from "./delete-menu"

export function DetailLayout({ breadcrumb, header, description, properties, children, comments, mobilePropertiesLast = false, deletion }: { breadcrumb: ReactNode; header: ReactNode; description: ReactNode; properties?: ReactNode; children: ReactNode; comments: ReactNode; mobilePropertiesLast?: boolean; deletion?: DetailDeletion }) {
  const [collapsed, setCollapsed] = usePersistedFlag("goaliath.detail-panel-collapsed")
  const columns = mobilePropertiesLast ? "lg:grid-cols-[minmax(0,1fr)_var(--side-w)]" : "md:grid-cols-[minmax(0,1fr)_var(--side-w)]"
  return <div data-bp={mobilePropertiesLast ? "lg" : "md"} data-collapsed={collapsed} className={`side-layout mx-auto grid max-w-7xl gap-8 md:p-8 ${columns}`}>
    <div className="min-w-0">
      {breadcrumb}
      <div className="mt-3 mb-5 flex items-start gap-2">
        <div className="min-w-0 flex-1">{header}</div>
        {deletion && <DeleteMenu {...deletion} />}
      </div>
      <div className="mb-6">{description}</div>
      {!mobilePropertiesLast && <div className="mb-6 md:hidden">{properties}</div>}
      {children}
      <div className="mt-8">{comments}</div>
    </div>
    <aside className="side-panel relative">
      {properties && <PanelEdge collapsed={collapsed} onToggle={() => setCollapsed(!collapsed)} />}
      <div className="side-panel-clip"><div className={`side-panel-body space-y-6 ${mobilePropertiesLast ? "" : "max-md:hidden"}`}>{properties}</div></div>
    </aside>
  </div>
}

export function PropertiesPanel({ children }: { children: ReactNode }) {
  return <section className="properties-panel"><h2>Properties</h2>{children}</section>
}

export function PropRow({ label, children }: { label: string; children: ReactNode }) {
  return <div className="prop-row"><span className="text-muted-foreground">{label}</span><div className="flex min-w-0 items-center">{children}</div></div>
}

export function Title({ name, onSave }: { name: string; onSave: (name: string) => Promise<unknown> }) {
  const [draft, setDraft] = useState<string | null>(null)
  const [error, setError] = useState("")
  const save = async () => {
    const next = draft?.trim()
    setDraft(null)
    if (!next || next === name) return
    try { await onSave(next); setError("") } catch (e) { setError(e instanceof Error ? e.message : String(e)); setDraft(next) }
  }
  return <span className="min-w-0">
    {draft === null
      ? <button type="button" className="detail-title" onClick={() => setDraft(name)}>{name}</button>
      : <input className="field-control detail-title-input" aria-label="Title" value={draft} autoFocus onChange={e => setDraft(e.target.value)} onBlur={() => void save()} onKeyDown={e => { if (e.nativeEvent.isComposing) return; if (e.key === "Enter") e.currentTarget.blur(); if (e.key === "Escape") setDraft(null) }} />}
    {error && <span className="field-error block" role="alert">{error}</span>}
  </span>
}

export { Breadcrumb, Comments, KindIcon, MarkdownEditor, PinButton, ProgressBar, StatusSelect }
export { Links, linkTypes } from "./links"

const nodeKey = (node: { kind: string; id: number }) => `${node.kind}:${node.id}`
const parentKey = (parent: ParentRef) => `${parent.kind}:${parent.id}`

// Only rows under the same parent are drop targets: dragging reorders within one level.
const siblingsOnly: CollisionDetection = (args) =>
  closestCenter({
    ...args,
    droppableContainers: args.droppableContainers.filter(
      (container) => container.data.current?.parent === args.active.data.current?.parent
    ),
  })

const siblingKeyboardCoordinates: KeyboardCoordinateGetter = (event, args) => {
  const { active, droppableContainers, droppableRects } = args.context
  const parent = active?.data.current?.parent
  const siblingRects = new Map(
    [...droppableRects].filter(([id]) => droppableContainers.get(id)?.data.current?.parent === parent)
  )
  return sortableKeyboardCoordinates(event, { ...args, context: { ...args.context, droppableRects: siblingRects } })
}

export function Contents({ parent, nodes, folded = false }: { parent: ParentRef; nodes: TreeNode[]; folded?: boolean }) {
  const reorder = useReorderChildren()
  const sensors = useSensors(
    useSensor(PointerSensor, { activationConstraint: { distance: 5 } }),
    useSensor(KeyboardSensor, { coordinateGetter: siblingKeyboardCoordinates })
  )
  const [dragging, setDragging] = useState<TreeNode | null>(null)
  const [drop, setDrop] = useState<{ id: string; edge: Edge } | null>(null)
  const levels = new Map<string, { parent: ParentRef; nodes: TreeNode[] }>()
  const index = (parent: ParentRef, nodes: TreeNode[]) => {
    levels.set(parentKey(parent), { parent, nodes })
    for (const node of nodes) if (node.kind === "project") index({ kind: "project", id: node.id }, node.children)
  }
  index(parent, nodes)

  function resolveDrop({ active, over, activatorEvent }: DragMoveEvent) {
    const level = levels.get(String(active.data.current?.parent))
    if (!over || !level) return null
    const ids = level.nodes.map(nodeKey)
    const from = ids.indexOf(String(active.id))
    const target = ids.indexOf(String(over.id))
    const edge = sortableEdge(active, over, activatorEvent, from, target)
    const to = finalIndex(from, target + Number(edge === "bottom"))
    return from < 0 || to === from ? null : { id: String(over.id), edge, from, to, level }
  }

  function updateDrop(event: DragMoveEvent) {
    setDrop((current) => {
      const next = resolveDrop(event)
      return current?.id === next?.id && current?.edge === next?.edge ? current : next && { id: next.id, edge: next.edge }
    })
  }

  return <div className="tree">
    <DndContext
      sensors={sensors}
      collisionDetection={siblingsOnly}
      onDragStart={({ active }) => setDragging(active.data.current?.node ?? null)}
      onDragMove={updateDrop}
      onDragOver={updateDrop}
      onDragCancel={() => { setDragging(null); setDrop(null) }}
      onDragEnd={(event) => {
        setDragging(null)
        setDrop(null)
        const next = resolveDrop(event)
        if (next && !reorder.isPending)
          reorder.mutate({
            parent: next.level.parent,
            items: arrayMove(next.level.nodes, next.from, next.to).map(({ kind, id }) => ({ kind, id })),
          })
      }}
    >
      <div className="tree-scroll detail-table-scroll overflow-x-auto overscroll-x-contain" role="region" aria-label="Contents" tabIndex={0}>
        <div className="tree-table">
          <div className="tree-head"><span>Name</span><span>Status</span><span>Progress</span><span className="text-center">Pin</span></div>
          <Level parent={parent} nodes={nodes} depth={0} folded={folded} drop={drop} busy={reorder.isPending} />
        </div>
      </div>
      <DragOverlay dropAnimation={null}>
        {dragging && <div className="drag-preview"><KindIcon kind={dragging.kind} size={14} /><span>{dragging.name}</span></div>}
      </DragOverlay>
    </DndContext>
    {reorder.error && <p className="field-error" role="alert">{reorder.error.message}</p>}
    {!nodes.length && <p className="empty-state">Nothing here yet. Add a task, project or routine below.</p>}
  </div>
}

type LevelProps = { parent: ParentRef; nodes: TreeNode[]; depth: number; folded: boolean; drop: { id: string; edge: Edge } | null; busy: boolean }

function Level({ nodes, ...props }: LevelProps) {
  return <SortableContext items={nodes.map(nodeKey)} strategy={verticalListSortingStrategy}>
    {nodes.map(node => <Node key={nodeKey(node)} node={node} {...props} />)}
  </SortableContext>
}

function Node({ node, parent, depth, folded, drop, busy }: Omit<LevelProps, "nodes"> & { node: TreeNode }) {
  const [open, setOpen] = useState(!folded)
  const project = useUpdateProject(node.id), task = useUpdateTask(node.id), routine = useUpdateRoutine(node.id)
  const { attributes, listeners, setNodeRef, setActivatorNodeRef, isDragging } =
    useSortable({
      id: nodeKey(node),
      data: { parent: parentKey(parent), node },
      disabled: busy,
    })
  const update = (patch: { pinned: boolean }) => node.kind === "project" ? project.mutate(patch) : node.kind === "task" ? task.mutate(patch) : routine.mutate(patch)
  const done = node.status === "done" || node.status === "cancelled" || node.status === "accomplished"
  return <div ref={setNodeRef} className={`relative ${isDragging ? "drag-source" : ""}`}>
    <DropLine edge={drop?.id === nodeKey(node) && drop.edge} />
    <div className="tree-row group">
      <div className="flex min-w-0 items-center gap-1.5" style={{ paddingInlineStart: `min(${depth * 22}px, 30%)` }}>
        <button
          type="button"
          ref={setActivatorNodeRef}
          {...attributes}
          {...listeners}
          aria-label={`Reorder ${node.name}`}
          className="tree-handle shrink-0 cursor-grab touch-none rounded px-0.5 text-muted-foreground group-focus-within:opacity-100 group-hover:opacity-100 active:cursor-grabbing [@media(hover:hover)]:opacity-0"
        >
          <GripVertical size={15} aria-hidden="true" />
        </button>
        {node.kind === "project"
          ? <button type="button" className="tree-toggle" aria-label={open ? "Collapse project" : "Expand project"} onClick={() => setOpen(!open)}>{open ? <ChevronDown size={14} /> : <ChevronRight size={14} />}</button>
          : <span className="w-5 shrink-0" />}
        <KindIcon kind={node.kind} />
        {node.kind !== "routine" && <ItemKey value={node.key} />}
        <span className="tree-name line-clamp-2 min-w-0 whitespace-normal [overflow-wrap:anywhere]">
          <span className={done ? "text-muted-foreground line-through" : undefined}>
            {node.kind === "project" ? <Link className="tree-link" to="/projects/$projectId" params={{ projectId: String(node.id) }}>{node.name}</Link> : node.kind === "task" ? <Link className="tree-link" to="/tasks/$taskId" params={{ taskId: String(node.id) }}>{node.name}</Link> : <Link className="tree-link" to="/routines/$routineId" params={{ routineId: String(node.id) }}>{node.name}</Link>}
          </span>
          {node.kind === "routine" && node.schedule_text && <span className="text-xs text-muted-foreground"> · {node.schedule_text}</span>}
        </span>
      </div>
      <div>{node.kind === "project" ? <StatusSelect kind="project" status={node.status} onChange={status => project.mutate({ status })} /> : node.kind === "task" ? <StatusSelect kind="task" status={node.status} onChange={status => task.mutate({ status })} /> : <StatusSelect kind="routine" status={node.status} onChange={status => routine.mutate({ status })} />}</div>
      <div className="max-md:hidden">{node.kind === "routine" ? <span className="text-xs text-muted-foreground">{node.streak} in a row</span> : <ProgressBar progress={node.progress} />}</div>
      <div className="flex justify-center"><PinButton pinned={node.pinned} onChange={pinned => update({ pinned })} /></div>
    </div>
    {node.kind === "project" && open && <Level parent={{ kind: "project", id: node.id }} nodes={node.children} depth={depth + 1} folded={folded} drop={drop} busy={busy} />}
  </div>
}

export function AddChild({ parent, allowRoutine = false }: { parent: ParentRef; allowRoutine?: boolean }) {
  const [open, setOpen] = useState(false), [kind, setKind] = useState("task"), [name, setName] = useState(""), [error, setError] = useState("")
  const task = useCreateTask(), project = useCreateProject(), routine = useCreateRoutine()
  const busy = task.isPending || project.isPending || routine.isPending
  const kinds = [
    { value: "task", label: "Task", icon: <KindIcon kind="task" size={14} /> },
    { value: "project", label: "Project", icon: <KindIcon kind="project" size={14} /> },
    ...(allowRoutine ? [{ value: "routine", label: "Routine", icon: <KindIcon kind="routine" size={14} /> }] : []),
  ]
  if (!open) return <button type="button" className="add-row" onClick={() => setOpen(true)}><Plus size={14} /> Add task, project{allowRoutine ? " or routine" : ""}</button>
  return <form className="flex flex-wrap items-center gap-2 py-3" onSubmit={async e => {
    e.preventDefault(); if (!name.trim() || busy) return
    try { const body = { name: name.trim(), parent }; if (kind === "task") await task.mutateAsync(body); else if (kind === "project") await project.mutateAsync(body); else await routine.mutateAsync(body); setName(""); setError("") } catch (e) { setError(e instanceof Error ? e.message : String(e)) }
  }}>
    <OptionSelect label="Kind" value={kind} options={kinds} onChange={setKind} className="w-32" />
    <input className="field-control min-w-48 flex-1" aria-label="Name" placeholder={`${kinds.find(k => k.value === kind)?.label} name`} value={name} onChange={e => setName(e.target.value)} onKeyDown={e => { if (e.key === "Escape") setOpen(false) }} autoFocus required />
    <Button type="submit" size="lg" disabled={busy || !name.trim()}>Add</Button>
    <Button type="button" size="lg" variant="ghost" onClick={() => setOpen(false)}>Cancel</Button>
    {error && <span className="field-error w-full" role="alert">{error}</span>}
  </form>
}

export function Crumb({ items }: { items: Crumbs }) { return <Breadcrumb items={items} /> }
export type { GoalColor }
