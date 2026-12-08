import { useState, type ReactNode } from "react"
import { Link } from "@tanstack/react-router"
import { ChevronDown, ChevronRight, Plus } from "lucide-react"
import { Button } from "@workspace/ui/components/button"
import { Breadcrumb, Comments, KindIcon, MarkdownEditor, PinButton, ProgressBar, StatusSelect } from "@/components"
import { OptionSelect } from "@/components/pickers"
import { useCreateProject, useCreateRoutine, useCreateTask, useUpdateProject, useUpdateRoutine, useUpdateTask } from "@/lib/api"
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

export function Contents({ nodes, folded = false }: { nodes: TreeNode[]; folded?: boolean }) {
  return <div className="tree">
    <div className="tree-head"><span>Name</span><span>Status</span><span>Progress</span><span className="text-center">Pin</span></div>
    {nodes.map(node => <Node key={`${node.kind}:${node.id}`} node={node} folded={folded} />)}
    {!nodes.length && <p className="empty-state">Nothing here yet. Add a task, project or routine below.</p>}
  </div>
}

function Node({ node, depth = 0, folded }: { node: TreeNode; depth?: number; folded: boolean }) {
  const [open, setOpen] = useState(!folded)
  const project = useUpdateProject(node.id), task = useUpdateTask(node.id), routine = useUpdateRoutine(node.id)
  const update = (patch: { pinned: boolean }) => node.kind === "project" ? project.mutate(patch) : node.kind === "task" ? task.mutate(patch) : routine.mutate(patch)
  const done = node.status === "done" || node.status === "cancelled" || node.status === "accomplished"
  return <>
    <div className="tree-row" style={{ paddingLeft: depth * 22 }}>
      <div className="flex min-w-0 items-center gap-2">
        {node.kind === "project"
          ? <button type="button" className="tree-toggle" aria-label={open ? "Collapse project" : "Expand project"} onClick={() => setOpen(!open)}>{open ? <ChevronDown size={14} /> : <ChevronRight size={14} />}</button>
          : <span className="w-5 shrink-0" />}
        <KindIcon kind={node.kind} />
        <span className={`min-w-[8ch] truncate ${done ? "text-muted-foreground line-through" : ""}`}>
          {node.kind === "project" ? <Link className="tree-link" to="/projects/$projectId" params={{ projectId: String(node.id) }}>{node.name}</Link> : node.kind === "task" ? <Link className="tree-link" to="/tasks/$taskId" params={{ taskId: String(node.id) }}>{node.name}</Link> : <Link className="tree-link" to="/routines/$routineId" params={{ routineId: String(node.id) }}>{node.name}</Link>}
        </span>
        {node.kind === "routine" && <span className="hidden min-w-0 shrink-[8] truncate text-xs text-muted-foreground sm:inline">{node.schedule_text}</span>}
      </div>
      <div>{node.kind === "project" ? <StatusSelect kind="project" status={node.status} onChange={status => project.mutate({ status })} /> : node.kind === "task" ? <StatusSelect kind="task" status={node.status} onChange={status => task.mutate({ status })} /> : <StatusSelect kind="routine" status={node.status} onChange={status => routine.mutate({ status })} />}</div>
      <div className="max-md:hidden">{node.kind === "routine" ? <span className="text-xs text-muted-foreground">{node.streak} in a row</span> : <ProgressBar progress={node.progress} />}</div>
      <div className="flex justify-center"><PinButton pinned={node.pinned} onChange={pinned => update({ pinned })} /></div>
    </div>
    {node.kind === "project" && open && node.children.map(child => <Node key={`${child.kind}:${child.id}`} node={child} depth={depth + 1} folded={folded} />)}
  </>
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
