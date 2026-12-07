import * as React from "react"
import { Select as SelectPrimitive } from "@base-ui/react/select"
import { cn } from "cn"
import { CheckIcon, ChevronDownIcon } from "lucide-react"
import { PortalContainer } from "./popover"

const Select = SelectPrimitive.Root

function SelectGroup({ className, ...props }: SelectPrimitive.Group.Props) {
  return (
    <SelectPrimitive.Group
      data-slot="select-group"
      className={className}
      {...props}
    />
  )
}

function SelectValue({ className, ...props }: SelectPrimitive.Value.Props) {
  return (
    <SelectPrimitive.Value
      data-slot="select-value"
      className={cn("flex min-w-0 items-center gap-1.5 truncate", className)}
      {...props}
    />
  )
}

/** `variant="bare"` drops the control chrome so the trigger can be a lozenge, chip or icon. */
function SelectTrigger({
  className,
  size = "default",
  variant = "default",
  chevron = true,
  children,
  ...props
}: SelectPrimitive.Trigger.Props & {
  size?: "sm" | "default"
  variant?: "default" | "subtle" | "bare"
  chevron?: boolean
}) {
  return (
    <SelectPrimitive.Trigger
      data-slot="select-trigger"
      data-size={size}
      data-variant={variant}
      className={cn(variant !== "bare" && "ui-control", className)}
      {...props}
    >
      {children}
      {chevron && (
        <ChevronDownIcon
          aria-hidden="true"
          className="ui-chevron pointer-events-none size-3.5"
        />
      )}
    </SelectPrimitive.Trigger>
  )
}

function SelectContent({
  className,
  children,
  side = "bottom",
  sideOffset = 4,
  align = "start",
  alignOffset = 0,
  alignItemWithTrigger = false,
  ...props
}: SelectPrimitive.Popup.Props &
  Pick<
    SelectPrimitive.Positioner.Props,
    "align" | "alignOffset" | "side" | "sideOffset" | "alignItemWithTrigger"
  >) {
  const container = React.useContext(PortalContainer)
  return (
    <SelectPrimitive.Portal container={container}>
      <SelectPrimitive.Positioner
        side={side}
        sideOffset={sideOffset}
        align={align}
        alignOffset={alignOffset}
        alignItemWithTrigger={alignItemWithTrigger}
        positionMethod={container ? "fixed" : undefined}
        className="isolate z-50"
      >
        <SelectPrimitive.Popup
          data-slot="select-content"
          className={cn("ui-menu", className)}
          {...props}
        >
          <SelectPrimitive.List>{children}</SelectPrimitive.List>
        </SelectPrimitive.Popup>
      </SelectPrimitive.Positioner>
    </SelectPrimitive.Portal>
  )
}

function SelectLabel({
  className,
  ...props
}: SelectPrimitive.GroupLabel.Props) {
  return (
    <SelectPrimitive.GroupLabel
      data-slot="select-label"
      className={cn("ui-menu-label", className)}
      {...props}
    />
  )
}

/** `indicator="checkbox"` shows a checkbox on the left, for `multiple` selects. */
function SelectItem({
  className,
  children,
  indicator = "check",
  ...props
}: SelectPrimitive.Item.Props & { indicator?: "check" | "checkbox" }) {
  return (
    <SelectPrimitive.Item
      data-slot="select-item"
      data-variant={indicator}
      className={cn("ui-menu-item", className)}
      {...props}
    >
      {indicator === "checkbox" && (
        <span className="ui-checkbox" aria-hidden="true">
          <CheckIcon className="size-3" strokeWidth={3} />
        </span>
      )}
      <SelectPrimitive.ItemText className="flex min-w-0 flex-1 items-center gap-2">
        {children}
      </SelectPrimitive.ItemText>
      {indicator === "check" && (
        <SelectPrimitive.ItemIndicator className="ui-check">
          <CheckIcon className="size-3.5" />
        </SelectPrimitive.ItemIndicator>
      )}
    </SelectPrimitive.Item>
  )
}

function SelectSeparator({
  className,
  ...props
}: SelectPrimitive.Separator.Props) {
  return (
    <SelectPrimitive.Separator
      data-slot="select-separator"
      className={cn("ui-menu-separator", className)}
      {...props}
    />
  )
}

export {
  Select,
  SelectContent,
  SelectGroup,
  SelectItem,
  SelectLabel,
  SelectSeparator,
  SelectTrigger,
  SelectValue,
}
