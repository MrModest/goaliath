import { createFileRoute } from "@tanstack/react-router"
import { ItemKey, LabelPicker, ParentPicker } from "@/components"
import {
  AddChild,
  Breadcrumb,
  Comments,
  Contents,
  DetailLayout,
  KindIcon,
  Links,
  MarkdownEditor,
  PinButton,
  ProgressBar,
  PropertiesPanel,
  PropRow,
  StatusSelect,
  Title,
  useTicketRoute,
} from "@/components/detail"
import { useDeleteTicket, useProject, useUpdateProject } from "@/lib/api"

export const Route = createFileRoute("/projects/$projectId")({
  component: ProjectPage,
})

function ProjectPage() {
  const key = Route.useParams().projectId
  const { data, error } = useProject(key)
  const project = useTicketRoute("project", data)
  const update = useUpdateProject(key)
  const remove = useDeleteTicket(key)
  if (!project)
    return <p className="p-8 text-sm text-muted-foreground">{error ? String(error) : "Loading…"}</p>

  const status = (
    <StatusSelect
      kind="project"
      status={project.status}
      onChange={(status) => update.mutate({ status })}
    />
  )
  const pin = (
    <PinButton
      pinned={project.pinned}
      onChange={(pinned) => update.mutate({ pinned })}
    />
  )

  return (
    <DetailLayout
      deletion={{
        kind: "project",
        name: project.name,
        parent: project.parent,
        mutation: remove,
      }}
      breadcrumb={<Breadcrumb items={project.breadcrumb} />}
      header={
        <div className="flex flex-wrap items-center gap-2.5">
          <KindIcon kind="project" size={24} />
          <ItemKey value={project.key} copy />
          <Title
            key={key}
            name={project.name}
            onSave={(name) => update.mutateAsync({ name })}
          />
          {status}
          <span title="Pin to sidebar">{pin}</span>
          {update.error && (
            <p className="field-error w-full" role="alert">
              {update.error.message}
            </p>
          )}
        </div>
      }
      description={
        <MarkdownEditor
          key={key}
          value={project.description}
          onSave={(description) => update.mutateAsync({ description })}
        />
      }
      properties={
        <PropertiesPanel>
          <PropRow label="Status">{status}</PropRow>
          <PropRow label="Sidebar pin">{pin}</PropRow>
          <PropRow label="Goal">
            {project.breadcrumb.find((crumb) => crumb.kind === "goal")?.name ?? "—"}
          </PropRow>
          <PropRow label="Parent">
            <ParentPicker
              value={project.parent && (project.breadcrumb.at(-1) ?? null)}
              allowNone
              exclude={key}
              onChange={(parent) => update.mutate({ parent })}
              className="w-full"
            />
          </PropRow>
          <PropRow label="Labels">
            <LabelPicker inlineEdit value={project.labels} onChange={(labels) => update.mutate({ labels })} />
          </PropRow>
          <PropRow label="Spaces">
            <LabelPicker
              inlineEdit
              kind="space"
              value={project.spaces}
              inherited={project.inherited_spaces}
              onChange={(spaces) => update.mutate({ spaces })}
            />
          </PropRow>
          <PropRow label="Created">
            {new Date(project.created_at).toLocaleDateString()}
          </PropRow>
        </PropertiesPanel>
      }
      comments={<Comments key={key} ticket={key} />}
    >
      <div className="mb-6 max-w-sm">
        <ProgressBar progress={project.progress} />
        <p className="mt-1 text-xs text-muted-foreground">
          {project.progress.done} of {project.progress.total} items done ·{" "}
          {project.pinned_step_count} steps pinned to Focus
        </p>
      </div>
      <Contents parent={key} nodes={project.children} />
      <AddChild parent={key} />
      <Links key={key} owner={key} links={project.links} />
    </DetailLayout>
  )
}
