import type { ReactNode } from "react"
import { toast } from "sonner"
import { cn } from "@workspace/ui/lib/utils"
import { Breadcrumb, ItemKey, KindIcon, LabelChips, PinButton, SpaceChips, StatusSelect, TicketLink } from "@/components"
import { useUpdateTask } from "@/lib/api"
import type { BacklogItem } from "@/lib/api-types"

export function ItemRowContent({ item, disabled, leading, hideBreadcrumb, hideChips }: {
  item: BacklogItem
  disabled?: boolean
  leading?: ReactNode
  hideBreadcrumb?: boolean
  hideChips?: boolean
}) {
  const task = useUpdateTask(item.key)
  const name = (
    <div className="flex min-w-0 flex-wrap items-center gap-2 md:flex-nowrap md:items-start md:[&>.item-key]:leading-5">
      <KindIcon kind={item.kind} className="md:mt-[2.5px]" />
      <ItemKey value={item.key} />
      <div className="contents md:flex md:min-w-0 md:flex-wrap md:items-center md:gap-x-2 md:gap-y-1">
        <TicketLink ticket={item} className={cn("wrap-anywhere hover:underline", hideChips && "max-md:basis-full")}>
          {item.name}
        </TicketLink>
        {!hideChips && (
          <>
            <SpaceChips spaces={item.effective_spaces} />
            <LabelChips labels={item.labels} max={2} />
          </>
        )}
      </div>
    </div>
  )

  return (
    <>
      <div className={cn("min-w-0", leading && "flex items-start gap-1", hideBreadcrumb && "md:col-span-2")}>
        {leading}
        {name}
      </div>
      {!hideBreadcrumb && (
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
