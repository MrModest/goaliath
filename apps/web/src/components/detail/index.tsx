import { useState, type ReactNode } from "react"
import { Link } from "@tanstack/react-router"
import { Breadcrumb, Comments, EnvChip, KindIcon, MarkdownEditor, PinButton, ProgressBar, StatusSelect } from "@/components"
import { useCreateProject, useCreateRoutine, useCreateTask, useEnvironments, useUpdateProject, useUpdateRoutine, useUpdateTask } from "@/lib/api"
import type { Breadcrumb as Crumbs, GoalColor, ParentRef, TreeNode } from "@/lib/api-types"
import { DeleteMenu, type DetailDeletion } from "./delete-menu"

export function DetailLayout({ breadcrumb, header, description, properties, children, comments, commentsRight = false, mobilePropertiesLast = false, deletion }: { breadcrumb: ReactNode; header: ReactNode; description: ReactNode; properties?: ReactNode; children: ReactNode; comments: ReactNode; commentsRight?: boolean; mobilePropertiesLast?: boolean; deletion?: DetailDeletion }) {
  const columns = mobilePropertiesLast ? "lg:grid-cols-[minmax(0,1fr)_280px]" : "md:grid-cols-[minmax(0,1fr)_280px]"
  return <div className={`mx-auto grid max-w-7xl gap-6 p-5 md:p-8 ${columns}`}>
    <div className="min-w-0">
      {breadcrumb}
      <div className="my-5 flex items-start gap-2">
        <div className="min-w-0 flex-1">{header}</div>
        {deletion && <DeleteMenu {...deletion} />}
      </div>
      {deletion?.mutation.error && <p className="field-error" role="alert">{deletion.mutation.error.message}</p>}
      <div className="mb-6">{description}</div>
      {!mobilePropertiesLast && <div className="mb-6 md:hidden">{properties}</div>}
      {children}
      {!commentsRight && <div className="mt-8">{comments}</div>}
    </div>
    <aside className="space-y-6"><div className={mobilePropertiesLast ? undefined : "hidden md:block"}>{properties}</div>{commentsRight && comments}</aside>
  </div>
}
export function PropertiesPanel({ children }: { children: ReactNode }) { return <section className="rounded border border-border p-4"><h2 className="mb-3 font-semibold">Properties</h2>{children}</section> }
export function PropRow({ label, children }: { label: string; children: ReactNode }) { return <div className="flex items-center justify-between gap-3 border-t border-border py-2 text-sm"><span className="text-muted-foreground">{label}</span><span>{children}</span></div> }
export function Title({ name, onSave }: { name: string; onSave: (name: string) => Promise<unknown> }) {
  const [draft, setDraft] = useState<string | null>(null)
  const [error, setError] = useState("")
  return <span>{draft === null ? <button className="text-left text-2xl font-bold" onClick={() => setDraft(name)}>{name}</button> : <form onSubmit={async e => { e.preventDefault(); if (!draft.trim()) return; try { await onSave(draft.trim()); setDraft(null); setError("") } catch (e) { setError(String(e)) } }}><input className="field-control" aria-label="Title" value={draft} onChange={e => setDraft(e.target.value)} onKeyDown={e => { if (e.key === "Escape") setDraft(null) }} autoFocus /><button type="submit">Save</button></form>}{error && <span role="alert">{error}</span>}</span>
}
export { Breadcrumb, Comments, KindIcon, MarkdownEditor, PinButton, ProgressBar, StatusSelect }
export function Contents({ nodes }: { nodes: TreeNode[] }) { return <div className="border-t border-border"><div className="hidden grid-cols-[minmax(0,1fr)_110px_110px_120px_30px] gap-2 py-2 text-xs uppercase text-muted-foreground md:grid"><span>Name</span><span>Status</span><span>Progress</span><span>Tags</span><span>Pin</span></div>{nodes.map(node => <Node key={`${node.kind}:${node.id}`} node={node} />)}</div> }
function Node({ node, depth = 0 }: { node: TreeNode; depth?: number }) {
  const [open, setOpen] = useState(true)
  const project = useUpdateProject(node.id), task = useUpdateTask(node.id), routine = useUpdateRoutine(node.id)
  const envs = useEnvironments().data ?? []
  const update = (patch: { pinned: boolean }) => node.kind === "project" ? project.mutate(patch) : node.kind === "task" ? task.mutate(patch) : routine.mutate(patch)
  return <><div className="grid grid-cols-[minmax(0,1fr)_auto] items-center gap-2 border-b border-border py-2 text-sm md:grid-cols-[minmax(0,1fr)_110px_110px_120px_30px]" style={{ paddingLeft: depth * 20 }}><div className="flex min-w-0 items-center gap-2">{node.kind === "project" && <button aria-label={open ? "Collapse project" : "Expand project"} onClick={() => setOpen(!open)}>{open ? "▾" : "▸"}</button>}<KindIcon kind={node.kind} />{node.kind === "project" ? <Link to="/projects/$projectId" params={{projectId:String(node.id)}}>{node.name}</Link> : node.kind === "task" ? <Link to="/tasks/$taskId" params={{taskId:String(node.id)}}>{node.name}</Link> : <Link to="/routines/$routineId" params={{routineId:String(node.id)}}>{node.name}</Link>}</div><div>{node.kind === "project" ? <StatusSelect kind="project" status={node.status} onChange={status => project.mutate({status})} /> : node.kind === "task" ? <StatusSelect kind="task" status={node.status} onChange={status => task.mutate({status})} /> : <StatusSelect kind="routine" status={node.status} onChange={status => routine.mutate({status})} />}</div><div>{node.kind === "routine" ? `${node.streak} in a row` : <ProgressBar progress={node.progress} />}</div><div className="hidden md:block">{node.kind === "routine" ? node.schedule_text : node.kind === "task" ? node.environment_ids.map(id => <EnvChip key={id} environment={envs.find(e => e.id === id)} />) : null}</div><PinButton pinned={node.pinned} onChange={pinned => update({pinned})} /></div>{node.kind === "project" && open && node.children.map(child => <Node key={`${child.kind}:${child.id}`} node={child} depth={depth + 1} />)}</>
}
export function AddChild({ parent, allowRoutine = false }: { parent: ParentRef; allowRoutine?: boolean }) {
  const [open, setOpen] = useState(false), [kind, setKind] = useState("task"), [name, setName] = useState(""), [error, setError] = useState("")
  const task = useCreateTask(), project = useCreateProject(), routine = useCreateRoutine()
  if (!open) return <button className="py-3 text-muted-foreground" onClick={() => setOpen(true)}>+ Add task, project{allowRoutine ? " or routine" : ""}</button>
  return <form className="flex flex-wrap gap-2 py-3" onSubmit={async e => { e.preventDefault(); if (!name.trim()) return; try { const body = {name: name.trim(), parent}; if (kind === "task") await task.mutateAsync(body); else if (kind === "project") await project.mutateAsync(body); else await routine.mutateAsync(body); setName(""); setOpen(false); setError("") } catch (e) { setError(String(e)) } }}><select aria-label="Kind" value={kind} onChange={e => setKind(e.target.value)}><option value="task">Task</option><option value="project">Project</option>{allowRoutine && <option value="routine">Routine</option>}</select><input className="field-control" aria-label="Name" value={name} onChange={e => setName(e.target.value)} autoFocus required /><button type="submit">Add</button><button type="button" onClick={() => setOpen(false)}>Cancel</button>{error && <span role="alert">{error}</span>}</form>
}
export function Crumb({ items }: { items: Crumbs }) { return <Breadcrumb items={items} /> }
export type { GoalColor }
