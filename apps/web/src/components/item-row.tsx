import type { ReactNode } from "react"
import { toast } from "sonner"
import { Breadcrumb, ItemKey, KindIcon, LabelChips, PinButton, SpaceChips, StatusSelect, TicketLink } from "@/components"
import { useUpdateTask } from "@/lib/api"
import type { BacklogItem } from "@/lib/api-types"

export function ItemRowContent({ item, disabled, leading, hideBreadcrumb }: {
  item: BacklogItem
  disabled?: boolean
  leading?: ReactNode
  hideBreadcrumb?: boolean
}) {
  const task = useUpdateTask(item.key)
  const name = (
    <div className="flex min-w-0 flex-wrap items-center gap-2">
      <KindIcon kind={item.kind} className="shrink-0" />
      <ItemKey value={item.key} />
      <TicketLink ticket={item} className="wrap-anywhere hover:underline">
        {item.name}
      </TicketLink>
      <SpaceChips spaces={item.effective_spaces} />
      <LabelChips labels={item.labels} max={2} />
    </div>
  )

  return (
    <>
      {leading ? <div className="flex min-w-0 items-center gap-1.5">{leading}{name}</div> : name}
      {hideBreadcrumb ? <div className="hidden md:block" /> : (
        <div className="col-span-3 row-start-2 min-w-0 wrap-anywhere md:col-span-1 md:row-auto">
          {item.breadcrumb.length ? (
            <Breadcrumb items={item.breadcrumb} />
          ) : (
            <span className="text-xs text-muted-foreground">
              No parent
            </span>
          )}
        </div>
      )}
      <div className="col-start-2 row-start-1 md:col-auto md:row-auto">
        <StatusSelect
          kind="task"
          status={item.status}
          disabled={disabled}
          onChange={(status) =>
            task.mutate(
              { status },
              { onError: (error) => toast.error(error.message) }
            )
          }
        />
      </div>
      <div className="col-start-3 row-start-1 md:col-auto md:row-auto">
        <PinButton
          pinned={item.pinned}
          onChange={(pinned) =>
            task.mutate(
              { pinned },
              { onError: (error) => toast.error(error.message) }
            )
          }
        />
      </div>
    </>
  )
}
