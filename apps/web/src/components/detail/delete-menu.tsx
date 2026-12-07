import { useRef } from "react"
import { useNavigate } from "@tanstack/react-router"
import { Button } from "@workspace/ui/components/button"
import { toast } from "sonner"
import type { useDeleteGoal } from "@/lib/api"
import type { ParentRef } from "@/lib/api-types"
import type { ItemKind } from "@/components/kind-icon"

export type DetailDeletion = {
  kind: ItemKind
  name: string
  parent?: ParentRef | null
  mutation: ReturnType<typeof useDeleteGoal>
}

const contents = {
  goal: null,
  project: null,
  task: "its steps and comments",
  routine: "its tick history and comments",
}

export function DeleteMenu({ kind, name, parent, mutation }: DetailDeletion) {
  const menu = useRef<HTMLDetailsElement>(null)
  const navigate = useNavigate()

  function remove() {
    const contained = contents[kind]
    if (
      !window.confirm(
        `Delete “${name}”${contained ? ` and ${contained}` : ""}?`
      )
    )
      return
    if (menu.current) menu.current.open = false
    mutation.mutate(undefined, {
      onError: (error) => toast.error(error.message),
      onSuccess: () => {
        if (parent?.kind === "goal")
          return navigate({
            to: "/goals/$goalId",
            params: { goalId: String(parent.id) },
            replace: true,
          })
        if (parent?.kind === "project")
          return navigate({
            to: "/projects/$projectId",
            params: { projectId: String(parent.id) },
            replace: true,
          })
        return navigate({ to: "/goals", replace: true })
      },
    })
  }

  return (
    <details ref={menu} className="relative shrink-0">
      <summary
        aria-label={`More ${kind} actions`}
        className="grid size-8 cursor-pointer list-none place-items-center rounded-md text-lg hover:bg-muted"
      >
        ⋯
      </summary>
      <div className="absolute right-0 z-10 origin-top-right animate-in rounded-md border border-border bg-popover p-1 shadow duration-150 fade-in-0 zoom-in-95">
        <Button
          type="button"
          variant="ghost"
          className="text-destructive"
          onClick={remove}
          disabled={mutation.isPending}
        >
          Delete
        </Button>
      </div>
    </details>
  )
}
