import { useState } from "react"
import { Plus, X } from "lucide-react"
import { Button } from "@workspace/ui/components/button"
import { ItemKey, KindIcon, ParentPicker, StatusBadge, TicketLink, type ParentChoice } from "@/components"
import { OptionSelect } from "@/components/pickers"
import { useCreateLink, useDeleteLink } from "@/lib/api"
import type { ItemKey as Key, Link } from "@/lib/api-types"

/** Every link type as either side reads it, in display order: the server's links::TYPES, each
 * stored name then its inverse. A new type is one entry there and one (or two) here. */
export const linkTypes = [
  { value: "blocks", label: "blocks" },
  { value: "blocked_by", label: "is blocked by" },
  { value: "depends_on", label: "depends on" },
  { value: "required_by", label: "is required by" },
  { value: "relates_to", label: "relates to" },
]

/** What the link picker offers (the server's /parents kinds). */
const linkable = ["goal", "project", "task"] as const

/** The Links section of a ticket's page: links grouped by how the ticket `owner` (a key) reads them. */
export function Links({ owner, links }: { owner: Key; links: Link[] }) {
  const remove = useDeleteLink()
  const groups = linkTypes
    .map((type) => ({ ...type, links: links.filter((link) => link.type === type.value) }))
    .filter((group) => group.links.length)
  return (
    <section aria-labelledby="item-links" className="mt-8">
      <h2 className="mb-1 font-semibold" id="item-links">
        Links
      </h2>
      {groups.map((group) => (
        <div key={group.value} role="group" aria-label={group.label}>
          <h3 className="group-heading">{group.label}</h3>
          {group.links.map((link) => (
            <div key={link.id} className="list-row group flex items-center gap-2">
              <KindIcon kind={link.item.kind} size={14} />
              <ItemKey value={link.item.key} />
              <span className="min-w-0 flex-1 truncate">
                <TicketLink className="tree-link" ticket={link.item}>{link.item.name}</TicketLink>
              </span>
              <StatusBadge status={link.item.status} />
              <Button
                type="button"
                size="icon-sm"
                variant="ghost"
                aria-label={`Remove link: ${group.label} ${link.item.key}`}
                title="Remove link"
                disabled={remove.isPending}
                className="group-focus-within:opacity-100 group-hover:opacity-100 [@media(hover:hover)]:opacity-0"
                onClick={() => remove.mutate(link.id)}
              >
                <X aria-hidden="true" />
              </Button>
            </div>
          ))}
        </div>
      ))}
      {remove.error && (
        <p className="field-error" role="alert">
          {remove.error.message}
        </p>
      )}
      <AddLink owner={owner} />
    </section>
  )
}

function AddLink({ owner }: { owner: Key }) {
  const [open, setOpen] = useState(false)
  const [type, setType] = useState(linkTypes[0].value)
  const [target, setTarget] = useState<ParentChoice<(typeof linkable)[number]> | null>(null)
  const create = useCreateLink()
  if (!open)
    return (
      <button type="button" className="add-row" onClick={() => setOpen(true)}>
        <Plus size={14} /> Add link
      </button>
    )
  const close = () => {
    setOpen(false)
    setTarget(null)
    create.reset()
  }
  return (
    <form
      className="flex flex-wrap items-center gap-2 py-3"
      onSubmit={(e) => {
        e.preventDefault()
        if (!target || create.isPending) return
        create.mutate(
          { type, from: owner, to: target.key },
          { onSuccess: () => setTarget(null) }
        )
      }}
      onKeyDown={(e) => {
        if (e.key === "Escape" && e.target === e.currentTarget) close()
      }}
    >
      <OptionSelect label="Link type" value={type} options={linkTypes} onChange={setType} className="w-40" />
      <ParentPicker
        kinds={linkable}
        label="Linked item"
        value={target}
        onChange={(_, choice) => setTarget(choice)}
        className="min-w-48 flex-1"
      />
      <Button type="submit" size="lg" disabled={!target || create.isPending}>
        Link
      </Button>
      <Button type="button" size="lg" variant="ghost" onClick={close}>
        Cancel
      </Button>
      {create.error && (
        <span className="field-error w-full" role="alert">
          {create.error.message}
        </span>
      )}
    </form>
  )
}
